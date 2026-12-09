use axum::{
    extract::{DefaultBodyLimit, Multipart, Path as AxPath, State},
    http::{header, StatusCode},
    response::{Html, IntoResponse, Response},
    routing::{delete, get, post},
    Json, Router,
};
use qrcode::{render::svg, render::unicode, QrCode};
use serde::Serialize;
use std::{
    net::SocketAddr,
    path::{Path, PathBuf},
    sync::Arc,
    time::UNIX_EPOCH,
};
use tokio::{fs, io::AsyncWriteExt};
use tower_http::{cors::CorsLayer, services::ServeDir};

struct App {
    dir: PathBuf,
    url: String,
}

#[derive(Serialize)]
struct FileInfo {
    name: String,
    size: u64,
    modified: u64,
}

type ApiErr = (StatusCode, String);

fn err<E: ToString>(e: E) -> ApiErr {
    (StatusCode::INTERNAL_SERVER_ERROR, e.to_string())
}

/// Deja solo un nombre de archivo seguro (sin rutas ni caracteres raros).
fn clean(n: &str) -> String {
    let n = n.rsplit(['/', '\\']).next().unwrap_or("");
    let c: String = n
        .chars()
        .filter(|c| !c.is_control() && !"<>:\"|?*".contains(*c))
        .collect();
    let c = c.trim().trim_start_matches('.').to_string();
    if c.is_empty() { "archivo".into() } else { c }
}

/// Si ya existe "foto.jpg" guarda como "foto (1).jpg".
async fn unique(dir: &Path, name: &str) -> PathBuf {
    let p = Path::new(name);
    let stem = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let ext = p.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    let mut path = dir.join(name);
    let mut i = 1;
    while fs::try_exists(&path).await.unwrap_or(false) {
        path = dir.join(format!("{stem} ({i}){ext}"));
        i += 1;
    }
    path
}

async fn index() -> Html<&'static str> {
    Html(include_str!("index.html"))
}

async fn info(State(s): State<Arc<App>>) -> Json<serde_json::Value> {
    Json(serde_json::json!({ "url": s.url }))
}

async fn qr(State(s): State<Arc<App>>) -> Response {
    let svg = QrCode::new(s.url.as_bytes())
        .map(|c| c.render::<svg::Color>().min_dimensions(220, 220).quiet_zone(true).build())
        .unwrap_or_default();
    ([(header::CONTENT_TYPE, "image/svg+xml")], svg).into_response()
}

async fn list(State(s): State<Arc<App>>) -> Json<Vec<FileInfo>> {
    let mut v = vec![];
    if let Ok(mut rd) = fs::read_dir(&s.dir).await {
        while let Ok(Some(e)) = rd.next_entry().await {
            if let Ok(m) = e.metadata().await {
                if m.is_file() {
                    let modified = m
                        .modified()
                        .ok()
                        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                        .map(|d| d.as_secs())
                        .unwrap_or(0);
                    v.push(FileInfo {
                        name: e.file_name().to_string_lossy().into(),
                        size: m.len(),
                        modified,
                    });
                }
            }
        }
    }
    v.sort_by(|a, b| b.modified.cmp(&a.modified));
    Json(v)
}

async fn upload(State(s): State<Arc<App>>, mut mp: Multipart) -> Result<StatusCode, ApiErr> {
    while let Some(mut f) = mp.next_field().await.map_err(err)? {
        let Some(name) = f.file_name().map(clean) else { continue };
        let path = unique(&s.dir, &name).await;
        let mut file = fs::File::create(&path).await.map_err(err)?;
        while let Some(chunk) = f.chunk().await.map_err(err)? {
            file.write_all(&chunk).await.map_err(err)?;
        }
        file.flush().await.map_err(err)?;
    }
    Ok(StatusCode::OK)
}

async fn remove(State(s): State<Arc<App>>, AxPath(name): AxPath<String>) -> Result<StatusCode, ApiErr> {
    fs::remove_file(s.dir.join(clean(&name))).await.map_err(err)?;
    Ok(StatusCode::OK)
}

#[tokio::main]
async fn main() {
    let dir = PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| "recibidos".into()));
    fs::create_dir_all(&dir).await.expect("no pude crear la carpeta");

    let ip = local_ip_address::local_ip()
        .map(|i| i.to_string())
        .unwrap_or_else(|_| "127.0.0.1".into());

    // Busca un puerto libre desde el 8080
    let mut listener = None;
    for port in 8080..8100u16 {
        if let Ok(l) = tokio::net::TcpListener::bind(SocketAddr::from(([0, 0, 0, 0], port))).await {
            listener = Some(l);
            break;
        }
    }
    let listener = listener.expect("no hay puertos libres entre 8080 y 8099");
    let port = listener.local_addr().unwrap().port();
    let url = format!("http://{ip}:{port}");

    let state = Arc::new(App { dir: dir.clone(), url: url.clone() });

    let app = Router::new()
        .route("/", get(index))
        .route("/upload", post(upload))
        .route("/qr.svg", get(qr))
        .route("/api/info", get(info))
        .route("/api/files", get(list))
        .route("/api/files/:name", delete(remove))
        .nest_service("/files", ServeDir::new(&dir))
        .layer(DefaultBodyLimit::disable())
        .layer(CorsLayer::permissive())
        .with_state(state);

    println!("\n  ShareTxShend listo\n");
    if let Ok(code) = QrCode::new(url.as_bytes()) {
        println!("{}", code.render::<unicode::Dense1x2>().quiet_zone(true).build());
    }
    println!("  Abre en cualquier dispositivo de tu red:  {url}");
    println!("  Archivos guardados en: {}", dir.display());
    println!("  (Ctrl+C para cerrar)\n");

    if std::env::var("NO_OPEN").is_err() {
        let _ = open::that(format!("http://127.0.0.1:{port}"));
    }
    axum::serve(listener, app).await.unwrap();
}
