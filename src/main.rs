// En Windows (release) no abre consola: la app es solo su ventana.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
#![cfg_attr(not(windows), allow(dead_code))]

use std::{
    fs::{self, File},
    io::{self, BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream, ToSocketAddrs, UdpSocket},
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

// Ventana nativa de Windows (en otros sistemas solo corre el servidor).
#[cfg(any(windows, gui_check))]
mod gui;

const PAGE: &str = include_str!("index.html");
const MAX_HEADER: usize = 64 * 1024;
// Bloques grandes para transferir: con bloques chicos (8 KB) la velocidad
// se limita a unas decenas de KB/s en WiFi.
const CHUNK: usize = 1024 * 1024;
// Primero el puerto 80 (el celular solo escribe la IP); si está ocupado, los demás.
const PORTS: [u16; 8] = [80, 8080, 8081, 8082, 8083, 8084, 8085, 8086];

struct State {
    inbox: PathBuf,
    outbox: PathBuf,
    port: u16,
    ips: Vec<String>,
}

/* ---------- utilidades ---------- */

fn command(program: &str) -> Command {
    let c = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut c = c;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        return c;
    }
    #[allow(unreachable_code)]
    c
}

fn ip_rank(ip: &str) -> u8 {
    if ip.starts_with("192.168.") { 0 }
    else if ip.starts_with("10.") { 1 }
    else if ip.starts_with("172.") { 2 }
    else { 3 }
}

fn local_ips() -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    // La IP de la ruta principal va primero: es la que usa la WiFi/cable real.
    if let Some(ip) = UdpSocket::bind("0.0.0.0:0").ok().and_then(|s| {
        s.connect("8.8.8.8:80").ok()?;
        s.local_addr().ok().map(|a| a.ip().to_string())
    }) {
        found.push(ip);
    }
    let mut others: Vec<String> = Vec::new();
    if cfg!(windows) {
        if let Ok(out) = command("ipconfig").output() {
            for line in String::from_utf8_lossy(&out.stdout).lines() {
                if line.contains("IPv4") {
                    if let Some(v) = line.rsplit(':').next() {
                        if let Some(tok) = v.split_whitespace().next() {
                            if tok.parse::<Ipv4Addr>().is_ok() { others.push(tok.to_string()); }
                        }
                    }
                }
            }
        }
    }
    others.sort_by_key(|i| ip_rank(i));
    found.extend(others);
    let mut seen = Vec::new();
    found.retain(|ip| {
        let ok = ip.parse::<Ipv4Addr>().map(|a| !a.is_loopback() && !a.is_link_local() && !a.is_unspecified()).unwrap_or(false);
        if ok && !seen.contains(ip) { seen.push(ip.clone()); true } else { false }
    });
    found
}

fn json_escape(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if c.is_control() => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

fn decode_url(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() + 0 && s.is_char_boundary(i + 1) && s.is_char_boundary(i + 3) {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) { out.push(v); i += 3; continue; }
        }
        out.push(if b[i] == b'+' { b' ' } else { b[i] });
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn pct_encode(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { o.push(b as char); } else { o.push_str(&format!("%{b:02X}")); }
    }
    o
}

fn safe_name(name: &str) -> String {
    let leaf = name.rsplit(['/', '\\']).next().unwrap_or("");
    let cleaned: String = leaf.chars().filter(|c| !c.is_control() && !"<>:\"|?*".contains(*c)).collect();
    let cleaned = cleaned.trim().trim_start_matches('.').trim_end_matches(['.', ' ']);
    if cleaned.is_empty() { "archivo".into() } else { cleaned.to_string() }
}

fn unique_path(dir: &Path, name: &str) -> PathBuf {
    let p = Path::new(name);
    let stem = p.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let ext = p.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    let mut candidate = dir.join(name);
    let mut n = 1;
    while candidate.exists() {
        candidate = dir.join(format!("{stem} ({n}){ext}"));
        n += 1;
    }
    candidate
}

fn query_get(q: &[(String, String)], key: &str) -> String {
    q.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone()).unwrap_or_default()
}

/* ---------- respuestas HTTP ---------- */

fn head(out: &mut TcpStream, status: &str, ctype: &str, len: u64, extra: &str) {
    let h = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {ctype}\r\nContent-Length: {len}\r\nConnection: close\r\n\
Access-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: GET, POST, DELETE, OPTIONS\r\n\
Access-Control-Allow-Headers: *\r\nAccess-Control-Allow-Private-Network: true\r\nX-Content-Type-Options: nosniff\r\n{extra}\r\n"
    );
    let _ = out.write_all(h.as_bytes());
}

fn respond(out: &mut TcpStream, status: &str, ctype: &str, body: &[u8]) {
    head(out, status, ctype, body.len() as u64, "");
    let _ = out.write_all(body);
}

fn text(out: &mut TcpStream, status: &str, msg: &str) {
    respond(out, status, "text/plain; charset=utf-8", msg.as_bytes());
}

/* ---------- carpetas y archivos ---------- */

/// `write` = ¿se quiere escribir? Devuelve la carpeta si esa petición tiene permiso.
fn box_dir<'a>(st: &'a State, name: &str, local: bool, write: bool) -> Option<&'a Path> {
    match (name, write) {
        ("inbox", true) => Some(&st.inbox),            // cualquiera puede enviarte archivos
        ("inbox", false) if local => Some(&st.inbox),  // solo esta PC ve lo recibido
        ("outbox", false) => Some(&st.outbox),         // el celular ve lo que la PC comparte
        ("outbox", true) if local => Some(&st.outbox), // solo esta PC comparte
        _ => None,
    }
}

/// (nombre, tamaño, fecha de modificación)
type Row = (String, u64, u64);

fn list_files(dir: &Path) -> Vec<Row> {
    let mut items = Vec::new();
    if let Ok(rd) = fs::read_dir(dir) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') { continue; }
            if let Ok(m) = e.metadata() {
                if m.is_file() {
                    let t = m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0);
                    items.push((name, m.len(), t));
                }
            }
        }
    }
    items.sort_by(|a, b| b.2.cmp(&a.2));
    items
}

fn file_list(dir: &Path) -> String {
    let body = list_files(dir).iter()
        .map(|(n, s, m)| format!("{{\"name\":\"{}\",\"size\":{},\"modified\":{}}}", json_escape(n), s, m))
        .collect::<Vec<_>>().join(",");
    format!("[{body}]")
}

/// Guarda el cuerpo de la petición directo en disco (sin cargar todo en memoria).
fn save_upload(rd: &mut BufReader<TcpStream>, length: u64, dir: &Path, name: &str) -> Result<(), String> {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let tmp = dir.join(format!(".{nanos}.part"));
    let mut f = File::create(&tmp).map_err(|e| e.to_string())?;
    let mut buf = vec![0u8; CHUNK];
    let mut n = 0u64;
    let mut body = rd.by_ref().take(length);
    loop {
        let r = match body.read(&mut buf) {
            Ok(0) => break,
            Ok(r) => r,
            Err(e) => { drop(f); let _ = fs::remove_file(&tmp); return Err(e.to_string()); }
        };
        if let Err(e) = f.write_all(&buf[..r]) { drop(f); let _ = fs::remove_file(&tmp); return Err(e.to_string()); }
        n += r as u64;
    }
    if n != length {
        drop(f);
        let _ = fs::remove_file(&tmp);
        return Err("Envío incompleto".into());
    }
    f.flush().map_err(|e| e.to_string())?;
    drop(f);
    let dest = unique_path(dir, &safe_name(name));
    fs::rename(&tmp, &dest).map_err(|e| { let _ = fs::remove_file(&tmp); e.to_string() })
}

fn send_file(out: &mut TcpStream, path: &Path, name: &str) {
    let Ok(mut f) = File::open(path) else { return text(out, "404 Not Found", "No encontrado"); };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    let ascii: String = name.chars().map(|c| if c.is_ascii() && !c.is_control() && c != '"' && c != '\\' { c } else { '_' }).collect();
    let extra = format!("Content-Disposition: attachment; filename=\"{ascii}\"; filename*=UTF-8''{}\r\n", pct_encode(name));
    head(out, "200 OK", "application/octet-stream", len, &extra);
    // Bloques de 1 MB (en vez de los 8 KB de io::copy) para llenar la red.
    let mut buf = vec![0u8; CHUNK];
    loop {
        match f.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => if out.write_all(&buf[..n]).is_err() { break; },
        }
    }
}

/* ---------- acciones de Windows (solo desde esta PC) ---------- */

fn open_path(p: &Path) {
    let prog = if cfg!(windows) { "explorer.exe" } else { "xdg-open" };
    let _ = command(prog).arg(p).spawn();
}

fn firewall() -> bool {
    if !cfg!(windows) { return false; }
    let ps = "Start-Process cmd -WindowStyle Hidden -Verb RunAs -ArgumentList '/c','netsh advfirewall firewall delete rule name=ShareTxShend & netsh advfirewall firewall add rule name=ShareTxShend dir=in action=allow protocol=TCP localport=80,8080-8090 profile=any'";
    command("powershell").args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", ps]).spawn().is_ok()
}

/* ---------- servidor ---------- */

fn handle(stream: TcpStream, st: Arc<State>) {
    let local = stream.peer_addr().map(|a| a.ip().is_loopback()).unwrap_or(false);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(120)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(120)));
    let _ = stream.set_nodelay(true); // sin esperas de Nagle: la causa de las descargas lentas
    let Ok(mut out) = stream.try_clone() else { return; };
    let mut rd = BufReader::with_capacity(256 * 1024, stream);

    let mut line = String::new();
    if rd.read_line(&mut line).unwrap_or(0) == 0 { return; }
    let mut it = line.split_whitespace();
    let (Some(method), Some(target)) = (it.next(), it.next()) else { return; };
    let (method, target) = (method.to_string(), target.to_string());

    let mut length = 0u64;
    let mut total = line.len();
    loop {
        line.clear();
        match rd.read_line(&mut line) { Ok(0) | Err(_) => return, Ok(n) => total += n }
        if total > MAX_HEADER { return; }
        if line.trim().is_empty() { break; }
        if let Some((k, v)) = line.split_once(':') {
            if k.eq_ignore_ascii_case("content-length") { length = v.trim().parse().unwrap_or(0); }
        }
    }

    let (path, qs) = target.split_once('?').unwrap_or((target.as_str(), ""));
    let q: Vec<(String, String)> = qs.split('&').filter(|p| !p.is_empty())
        .map(|p| { let (k, v) = p.split_once('=').unwrap_or((p, "")); (decode_url(k), decode_url(v)) }).collect();

    if method == "OPTIONS" { return respond(&mut out, "204 No Content", "text/plain", b""); }

    match (method.as_str(), path) {
        ("GET", "/") => respond(&mut out, "200 OK", "text/html; charset=utf-8", PAGE.as_bytes()),
        ("GET", "/api/info") => {
            let ips = st.ips.iter().map(|i| format!("\"{i}\"")).collect::<Vec<_>>().join(",");
            let body = format!("{{\"ips\":[{ips}],\"port\":{},\"local\":{local}}}", st.port);
            respond(&mut out, "200 OK", "application/json", body.as_bytes());
        }
        ("GET", "/api/files") => match box_dir(&st, &query_get(&q, "box"), local, false) {
            Some(d) => respond(&mut out, "200 OK", "application/json; charset=utf-8", file_list(d).as_bytes()),
            None => text(&mut out, "403 Forbidden", "Sin permiso"),
        },
        ("POST", "/upload") => match box_dir(&st, &query_get(&q, "box"), local, true) {
            Some(d) => match save_upload(&mut rd, length, d, &query_get(&q, "name")) {
                Ok(()) => text(&mut out, "200 OK", "OK"),
                Err(e) => text(&mut out, "400 Bad Request", &e),
            },
            None => text(&mut out, "403 Forbidden", "Sin permiso"),
        },
        ("GET", p) if p.starts_with("/files/") => {
            let rest = &p[7..];
            let (b, n) = rest.split_once('/').unwrap_or((rest, ""));
            let name = safe_name(&decode_url(n));
            match box_dir(&st, b, local, false) {
                Some(d) => send_file(&mut out, &d.join(&name), &name),
                None => text(&mut out, "403 Forbidden", "Sin permiso"),
            }
        }
        ("DELETE", p) if p.starts_with("/api/files/") && local => {
            let rest = &p[11..];
            let (b, n) = rest.split_once('/').unwrap_or((rest, ""));
            match box_dir(&st, b, local, true) {
                Some(d) if fs::remove_file(d.join(safe_name(&decode_url(n)))).is_ok() => text(&mut out, "200 OK", "OK"),
                _ => text(&mut out, "404 Not Found", "No encontrado"),
            }
        }
        ("POST", "/api/open") if local => match box_dir(&st, &query_get(&q, "box"), local, true) {
            Some(d) => { open_path(&d.join(safe_name(&query_get(&q, "name")))); text(&mut out, "200 OK", "OK") }
            None => text(&mut out, "403 Forbidden", "Sin permiso"),
        },
        ("POST", "/api/folder") if local => match box_dir(&st, &query_get(&q, "box"), local, true) {
            Some(d) => { open_path(d); text(&mut out, "200 OK", "OK") }
            None => text(&mut out, "403 Forbidden", "Sin permiso"),
        },
        ("POST", "/api/firewall") if local => {
            if firewall() { text(&mut out, "200 OK", "OK") } else { text(&mut out, "501 Not Implemented", "No disponible") }
        }
        ("POST", "/api/quit") if local => { text(&mut out, "200 OK", "OK"); std::process::exit(0); }
        _ => text(&mut out, "404 Not Found", "No encontrado"),
    }
}

/* ---------- cliente: enviar a otra PC ---------- */

fn addr(ip: &str, port: u16) -> String {
    if port == 80 { ip.to_string() } else { format!("{ip}:{port}") }
}

fn connect(a: &str) -> io::Result<TcpStream> {
    let full = if a.contains(':') { a.to_string() } else { format!("{a}:80") };
    let sa = full.to_socket_addrs()?.next()
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "Dirección inválida"))?;
    let s = TcpStream::connect_timeout(&sa, Duration::from_millis(1500))?;
    s.set_read_timeout(Some(Duration::from_secs(5)))?;
    s.set_write_timeout(Some(Duration::from_secs(60)))?;
    let _ = s.set_nodelay(true);
    Ok(s)
}

fn is_sharetx(a: &str) -> bool {
    let Ok(mut s) = connect(a) else { return false };
    if write!(s, "GET /api/info HTTP/1.1\r\nHost: {a}\r\nConnection: close\r\n\r\n").is_err() { return false; }
    let mut buf = Vec::new();
    let _ = s.take(16 * 1024).read_to_end(&mut buf);
    let r = String::from_utf8_lossy(&buf);
    r.starts_with("HTTP/1.1 200") && r.contains("\"ips\"")
}

/// Busca la otra PC: prueba la IP tal cual y los puertos que usa la app (en paralelo).
fn find_peer(input: &str) -> Option<String> {
    let t = input.trim().trim_start_matches("http://").trim_start_matches("https://");
    let t = t.split('/').next().unwrap_or("").trim();
    if t.is_empty() { return None; }
    let has_port = t.rsplit_once(':').map_or(false, |(_, p)| p.parse::<u16>().is_ok());
    let tries: Vec<String> = if has_port { vec![t.to_string()] } else { PORTS.iter().map(|p| addr(t, *p)).collect() };
    thread::scope(|sc| {
        let hs: Vec<_> = tries.iter().map(|a| sc.spawn(move || is_sharetx(a))).collect();
        hs.into_iter().zip(&tries).find_map(|(h, a)| h.join().unwrap_or(false).then(|| a.clone()))
    })
}

/// Sube un archivo a la carpeta `recibidos` de la otra PC, avisando el progreso.
fn upload_to(a: &str, file: &Path, name: &str, prog: &mut dyn FnMut(u64, u64)) -> Result<(), String> {
    let mut f = File::open(file).map_err(|e| e.to_string())?;
    let len = f.metadata().map_err(|e| e.to_string())?.len();
    let mut s = connect(a).map_err(|_| "No se pudo conectar con la otra PC".to_string())?;
    let _ = s.set_read_timeout(Some(Duration::from_secs(120)));
    let io_err = |_| "Se cortó la conexión".to_string();
    write!(s, "POST /upload?box=inbox&name={} HTTP/1.1\r\nHost: {a}\r\nContent-Type: application/octet-stream\r\n\
Content-Length: {len}\r\nConnection: close\r\n\r\n", pct_encode(name)).map_err(io_err)?;
    let mut buf = vec![0u8; CHUNK];
    let mut sent = 0u64;
    prog(0, len);
    while sent < len {
        let n = f.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 { break; }
        let n = n.min((len - sent) as usize);
        s.write_all(&buf[..n]).map_err(io_err)?;
        sent += n as u64;
        prog(sent, len);
    }
    if sent != len { return Err("El archivo cambió mientras se enviaba".into()); }
    let mut resp = Vec::new();
    let _ = s.take(4096).read_to_end(&mut resp);
    let resp = String::from_utf8_lossy(&resp);
    if resp.starts_with("HTTP/1.1 200") { Ok(()) }
    else { Err(resp.split("\r\n\r\n").nth(1).filter(|b| !b.is_empty()).unwrap_or("La otra PC no lo aceptó").to_string()) }
}

#[cfg(not(windows))]
fn park_forever() -> ! { loop { thread::park(); } }

fn main() {
    let base = std::env::args().nth(1).map(PathBuf::from).unwrap_or_else(|| {
        std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf())).unwrap_or_else(|| PathBuf::from("."))
    });
    let inbox = base.join("recibidos");
    let outbox = base.join("compartidos");
    if fs::create_dir_all(&inbox).is_err() || fs::create_dir_all(&outbox).is_err() {
        eprintln!("No pude crear las carpetas en {}", base.display());
        return;
    }
    let Some((listener, port)) = PORTS.iter().find_map(|p| TcpListener::bind(("0.0.0.0", *p)).ok().map(|l| (l, *p))) else {
        eprintln!("No pude abrir ningún puerto ({PORTS:?}).");
        return;
    };
    let st = Arc::new(State { inbox, outbox, port, ips: local_ips() });
    let url = format!("http://127.0.0.1:{port}");
    if cfg!(debug_assertions) {
        println!("ShareTxShend en {url}  (red: {:?})\nrecibidos: {}", st.ips, st.inbox.display());
    }

    {
        let st = st.clone();
        thread::spawn(move || {
            for s in listener.incoming().flatten() {
                let st = st.clone();
                thread::spawn(move || handle(s, st));
            }
        });
    }

    #[cfg(windows)]
    {
        gui::run(st);
        std::process::exit(0); // al cerrar la ventana se cierra todo
    }
    #[cfg(not(windows))]
    {
        let _ = st;
        println!("Abre {url} en el navegador.");
        park_forever();
    }
}
