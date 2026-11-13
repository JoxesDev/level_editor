# Editor de niveles · MusicGame2Ds

Editor de escritorio Rust/egui con cuatro pestañas: Notas, Efectos, Lyrics y Previsualización.

**Efectos** permite animar propiedades con keyframes, editar el inicio y la
duración de los bloques y mover o recortar directamente en la línea de tiempo.
Consulta [uso y reglas de diseño de efectos](docs/effects-ui.md).

## Ejecutar

Abre `run.bat` o ejecuta `tools\cargo.cmd run --release` en esta carpeta.
El lanzador compila los cambios antes de abrir la aplicación. El helper configura
Cargo y el enlazador de Windows para evitar el fallo de arranque del enlazador GNU.

La pestaña **Notas** usa los sprites originales de Unity para las notas y los receptores,
el color global `elementsColor`, la proporción de los carriles y las colas de hold del juego.
La cuadrícula, selección y zoom temporal son herramientas de edición. La forma de onda se
puede activar como ayuda. Esta vista sigue siendo un lienzo de edición en Rust.

Pulsa **BPM** en la barra para configurar el tempo en pulsos por minuto y confirma con
**Aplicar BPM**. **Desde el inicio** ajusta el tempo inicial; **Desde el cursor** añade
un cambio en la posición capturada al abrir el control, ajustada a la cuadrícula.
Los cambios posteriores se conservan y puedes deshacer o rehacer cada ajuste.
El tempo se guarda en el proyecto y se exporta al juego.

Cada nivel puede usar una imagen PNG o JPEG como fondo. En **Ajustes y Metadatos**
elige **Imagen de fondo del nivel > Elegir imagen...** y guarda los cambios; también
está disponible en el catálogo de **Efectos**. **Quitar imagen** recupera el color
del nivel. El proyecto conserva la selección, y las exportaciones `.beat`, carpetas
de nivel y ZIP copian la imagen con una ruta relativa para compartir el nivel.
Si falta el archivo, el editor muestra su ruta para que puedas volver a elegirlo.

Cada nivel también puede elegir una fuente **TTF u OTF** para las letras y el HUD.
Usa **Metadatos Canción > Fuente para letras y HUD**, el botón **Fuente del nivel...**
en Previsualización o el panel de fuentes en Lyrics. El editor comprueba el archivo
y muestra su nombre; Unity permite ver el resultado en las letras y los marcadores.
**Quitar fuente** recupera la tipografía del juego. La selección se guarda en
`.beatproj` y la fuente se incluye al exportar `.beat`, una carpeta de nivel o ZIP.
Las fuentes ausentes o dañadas se indican en el selector y en Validar Nivel.

**Cuadrícula** elige la subdivisión para dibujar las guías y colocar notas:
**1/4 (negra)** equivale a un pulso, **1/8 (corchea)** a medio pulso y
**1/16 (semicorchea)** a un cuarto de pulso. **Libre** permite colocar sin ajuste.
Esto es distinto del compás: **Sincronización** permite configurar 4/4, 3/4, 6/8
y cambios de compás. El contador, las guías y el metrónomo usan ese mapa.

## Funciones adaptadas del editor web

La app incluye edición vertical y DAW, herramientas de selección/portapapeles,
generación de dificultades, paleta y generador de efectos, mezclador de ocho stems,
metrónomo, Tap Tempo, karaoke por palabras/frases y transcripción opcional.
**Archivo** permite abrir `.chart`/`.beat`/`.beatproj`, cargar audio, exportar niveles
o un ZIP y recuperar el guardado automático. **Notas** ofrece el selector de vista
y las herramientas de edición; **Multipista** abre el mezclador.

El detalle y las condiciones de cada función están en [MIGRACION_NEXTJS.md](MIGRACION_NEXTJS.md).
La transcripción utiliza una clave propia de Deepgram, introducida en Lyrics o en
`MUSICGAME_DEEPGRAM_API_KEY`; no se guarda con el nivel.

La pestaña **Lyrics** incluye **Animaciones en tiempo real · Unity**, con
**Ampliar letras**, un cursor de frase y **Repetir frase**. Inicia el Player
automáticamente al abrir letras; muestra las entradas, salidas, offsets y efectos
del mismo motor que utiliza el juego, incluso al editar en pausa o retroceder.
En las opciones de animación puedes ajustar retraso, curva, desfase entre letras
y semilla de dispersión. Los ámbitos Frase, Palabra y Carácter se aplican una vez
en su nivel correspondiente. Las animaciones se conservan en `.beatproj`, `.beat`
y `.chart` (mediante el campo compatible `LyricsData` de `[Song]`).

## Previsualización del juego

**Previsualización** muestra imágenes del Player de Unity construido desde este proyecto:
la escena `Game.unity`, cámara, prefabs, receptores, HUD, letras y efectos reales.
Ya no muestra la simulación dibujada con formas genéricas en Rust. El antiguo heartbeat
del Editor C# no se considera prueba de conexión con el render.

1. Abre el proyecto del juego en Unity y espera a que compile.
2. Genera el Player auxiliar una vez desde PowerShell:

   ```powershell
   .\build_preview.ps1
   # Proyecto en otra carpeta:
   .\build_preview.ps1 -ProjectPath 'D:\MiJuego'
   ```

   También está disponible en Unity: **Tools > MusicGame2Ds > Build Native Level Editor Preview**.
3. Abre el editor Rust, carga una canción y entra a **Previsualización > Iniciar Unity**.
4. Usa el transporte del editor para reproducir, pausar o mover el cursor. Los cambios
   se sincronizan también con el audio pausado y al cambiar de pista.

El Player debe regenerarse después de cambiar los scripts, escenas o recursos del juego.
El ejecutable esperado es `unity-preview/MusicGamePreview.exe`; también puede indicarse
con la variable `MUSICGAME_PREVIEW_EXE`.

**100 % · 1:1** asigna cada píxel del render a un píxel físico de pantalla, incluyendo
el escalado DPI de Windows. Aparecen barras de desplazamiento si la imagen no cabe.
**Ajustar** conserva el aspecto 16:9 y muestra el porcentaje aplicado.
Las resoluciones disponibles son 1920×1080, 1280×720 y 960×540. La velocidad de notas
se expresa en unidades de Unity por segundo (por defecto 3, rango 1–7), como en el juego.

El perfil usa los diamantes y líneas clásicos, letras visibles y los ajustes visuales
predeterminados del juego, independientemente de las preferencias guardadas del jugador.
Rust mantiene el audio y el reloj de transporte. El Player permanece silenciado y recibe
el tiempo exacto del cursor; no guarda puntuación, monedas ni progreso. Autoplay anima
los receptores y holds; A/S/J/K/L permiten activar los receptores manualmente.
El selector de **FPS** en **Efectos** y **Previsualización** cambia el límite de
captura de Unity entre 15, 24, 30, 45 y 60 FPS sin reiniciar el Player. El límite
inicial es 30 FPS y la tasa real depende de la resolución y la carga del nivel.
La fidelidad visual se refiere
a la escena y el perfil de preview; no supone identidad temporal de partículas aleatorias
ni una comparación automática píxel a píxel con una partida del usuario. El pulso derivado
del audio se calcula a partir del PCM del audio principal; puede diferir del espectro de salida del juego
cuando hay ecualización, cambios de velocidad o diferencias de frecuencia de muestreo.

## Sincronización y diagnóstico

Cada Player usa una carpeta exclusiva `.sync/sessions/<sesión>/`. Su
`live_preview.json` contiene el perfil, la sesión, el tiempo, la pista y la revisión.
También envía `background_path` absoluto y `background_revision` para actualizar la
imagen seleccionada, incluso al reemplazar el archivo sin cambiar su nombre.
`font_path` y `font_revision` hacen lo mismo para la fuente, sin recargarla al
editar notas o desplazar el cursor.
Cada revisión referencia un `.beat` completo inmutable, publicado antes de la solicitud.
Unity publica dos buffers de imagen y `unity_preview_status.json` con la sesión, revisión,
resolución y número de frame. Rust descarta resultados de otra sesión o revisión.
Los archivos se reemplazan atómicamente para evitar lecturas parciales.

La carpeta base de sincronización se puede cambiar con `MUSICGAME_EDITOR_SYNC_DIR`;
las sesiones se crean dentro de su subcarpeta `sessions`. Dos ventanas del editor
pueden previsualizar niveles distintos sin compartir solicitudes, imágenes o estado.
El editor solo publica solicitudes mientras tiene un Player de preview iniciado.
El log está en `.sync/sessions/<sesión>/unity-player.log`. El editor cierra su Player auxiliar
al detener la preview o cerrar la aplicación; el Player también sale si deja de recibir
actividad durante 15 segundos.

## Formatos y pruebas

Importación/exportación de carpetas de canciones con `.beat` y `config.json`, proyectos
`.beatproj`, letras LRC y NetEase/YRC. El workspace conserva las pruebas de compatibilidad
de formato y timing con canciones reales del juego.

```powershell
tools\cargo.cmd test --workspace
tools\cargo.cmd build --release
```
