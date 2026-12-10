# ShareTxShend 0.4 — Enviar y Recibir

En la PC es una ventana nativa de Windows con dos botones grandes arriba: **Enviar** y **Recibir**. En el celular se usa desde el navegador. Sirve para PC ↔ PC y PC ↔ celular en la misma red WiFi/cable.
Sin dependencias de Rust (solo la biblioteca estándar).

## Cómo se usa

**PC → PC** (solo la app en las dos):
1. Las dos PC abren `sharetxshend.exe`.
2. La que recibe toca **Recibir**: ahí sale su dirección (ej. `192.168.1.20`).
3. La que envía toca **Enviar → A otra PC**, escribe esa IP y **Elegir archivos y enviar…** (o los arrastra a la ventana).
4. Los archivos aparecen en **Recibir** de la otra PC (la ventana parpadea en la barra de tareas).

**PC → celular**:
1. En la PC: **Enviar → A un celular**, elige o arrastra los archivos (quedan en la lista de listos para el celular).
2. En el celular escribe en el navegador la IP de la PC (ej. `192.168.1.20`) → botón **Recibir**.

**Celular → PC**:
1. En el celular escribe la IP de la PC → botón **Enviar** → elige los archivos.
2. En la PC aparecen en **Recibir**. Se guardan en la carpeta `recibidos`.

La app es cliente y servidor a la vez: la misma app recibe y envía.
El celular necesita su navegador porque no tiene la app; en PC la ventana es nativa de Windows (API Win32 directa, sin Edge ni navegador).

## Si el celular no abre la página
Casi siempre es el Firewall de Windows (sobre todo si la WiFi está marcada como "Pública").
En **Recibir** toca **Permitir en firewall** (abajo a la derecha; Windows pedirá confirmar una vez).
Tambien comprueba que el celular use la misma WiFi (no datos móviles) y la IP que muestra la app.

## Carpetas
- `recibidos`: lo que te envían.
- `compartidos`: lo que pones para el celular.
Las dos se crean junto al `.exe`.

## Compilar (Windows, sin Visual Studio)
```powershell
powershell -ExecutionPolicy Bypass -File .\compila.ps1
```
Usa Rust `x86_64-pc-windows-gnu` + GCC de MSYS2 MinGW64 (`C:\msys64\mingw64\bin`). El `.exe` queda en `dist\sharetxshend.exe`.
`compila.ps1` usa `windres` (viene con MinGW64) para meter en el `.exe` el ícono y el manifiesto de la carpeta `res` (estilo moderno de los botones). No necesita Visual Studio ni crates externos.
Para ver mensajes de consola al depurar: `cargo run` (modo debug).

## Puertos
Intenta usar el puerto 80 (así solo se escribe la IP). Si está ocupado usa 8080–8086 y la app muestra la IP con el puerto (`192.168.1.20:8080`).
