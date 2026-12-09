# ShareTxShend

Comparte archivos entre PC y celular por la red local (WiFi), sin nube y sin instalar nada en el otro dispositivo.

## Compilar (Windows)

```powershell
git clone https://github.com/MR-Rodolfo/sharetxshend.git
cd sharetxshend
.\compila.ps1 -Run
```

Si no tienes Rust, el script intenta instalarlo con winget. El resultado queda en `dist\sharetxshend.exe`.

En Linux/macOS: `cargo run --release`.

## Usar

1. Abre `sharetxshend.exe`. Se abre el navegador y en la terminal sale un codigo QR.
2. En el celular u otra PC (misma red WiFi) escanea el QR o escribe la direccion `http://IP:8080`.
3. Elige archivos y se guardan en la carpeta `recibidos` del equipo donde corre la app. Desde cualquier dispositivo puedes descargarlos o borrarlos; los nuevos avisan solos.
4. Para enviar a otro equipo que tambien tenga la app abierta, escribe su IP en "Enviar a otro equipo".

Nota: permite el acceso en el Firewall de Windows (red privada) la primera vez.
