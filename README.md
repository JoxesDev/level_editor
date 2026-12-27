# Editor de niveles · MusicGame2Ds

Editor de escritorio Rust/egui con cuatro pestañas: Notas, Efectos, Lyrics y Previsualización.

**Efectos** permite animar propiedades con keyframes, editar el inicio y la
duración de los bloques y mover o recortar directamente en la línea de tiempo.
Consulta [uso y reglas de diseño de efectos](docs/effects-ui.md).

## Ejecutar

Abre `run.bat` o ejecuta `tools\cargo.cmd run --release` en esta carpeta.
El lanzador compila solo la aplicación antes de abrirla; el MCP puede seguir
conectado a Codex o Antigravity. El helper configura Cargo y el enlazador de
Windows para evitar el fallo de arranque del enlazador GNU.

Para compilar solo el editor manualmente:

```powershell
tools\cargo.cmd build --release --package editor_app --bin level_editor
```

Si modificas el servidor MCP, desconéctalo de sus clientes antes de recompilar
`level_editor_mcp`: Windows bloquea su ejecutable mientras está en uso.

La pestaña **Notas** usa los sprites originales de Unity para las notas y los receptores,
el color global `elementsColor`, la proporción de los carriles y las colas de hold del juego.
La cuadrícula, selección y zoom temporal son herramientas de edición. La forma de onda se
puede activar como ayuda. Esta vista sigue siendo un lienzo de edición en Rust.

Pulsa **BPM** en la barra para configurar el tempo en pulsos por minuto y confirma con
**Aplicar BPM**. **Desde el inicio** ajusta el tempo inicial; **Desde el cursor** añade
un cambio en la posición capturada al abrir el control, ajustada a la cuadrícula.
Los cambios posteriores se conservan y puedes deshacer o rehacer cada ajuste.
El tempo se guarda en el proyecto y se exporta al juego.

Cada nivel puede usar una imagen PNG, JPEG o GIF como fondo. En **Ajustes y Metadatos**
elige **Imagen de fondo del nivel > Elegir imagen...** y guarda los cambios; también
está disponible en el catálogo de **Efectos**. **Quitar imagen** recupera el color
del nivel. El proyecto conserva la selección, y las exportaciones `.beat`, carpetas
de nivel y ZIP copian la imagen con una ruta relativa para compartir el nivel.
Si falta el archivo, el editor muestra su ruta para que puedas volver a elegirlo.
La animación GIF se repite y sigue el tiempo de la canción tanto en **Notas** y
**Previsualización** como en el juego.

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

## Versión web para iPhone y iPad

El mismo editor se compila a WebAssembly y se abre en Safari. En el iPhone usa
**Compartir > Añadir a pantalla de inicio** para tenerlo como app a pantalla completa;
después de la primera visita también abre sin conexión.

```powershell
node web/build.mjs          # genera web/dist
node web/serve.mjs          # lo abre en http://localhost:5190
node --test web/test/web.test.mjs       # pruebas de la parte JavaScript
```

`vercel.json` ya contiene la configuración para Vercel: importa el repositorio como
proyecto y no cambies nada. La primera compilación instala Rust allí.

- **Archivos:** los proyectos se guardan en el navegador (**Archivo > Mis proyectos**).
  Safari puede borrarlos si se eliminan sus datos: exporta un ZIP para conservar una
  copia o pasar el nivel al PC. **Abrir canción** acepta ese ZIP o varios archivos.
- **Gestos:** toca para poner o quitar una nota, arrastra para un hold y mantén
  pulsado para el menú. Dos dedos mueven la canción y hacen zoom; con uno basta fuera
  de los carriles o con la herramienta **Mover**.
- **Sin Unity:** la vista real del juego y el servidor MCP son solo de escritorio;
  **Previsualización** muestra la simulación del editor.
- **Transcripción:** la petición a Deepgram, con tu clave y el audio, pasa por tu
  proyecto de Vercel, porque Safari no permite hacerla directamente.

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

En **Lyrics > Importar letra…** puedes cargar `.yaml` o `.yml` con una lista
`lines`. Cada frase usa `text`, `start_ms` y `end_ms`. Sus `words` llevan
`text` y `start_ms`. Si cargas palabras sincronizadas, conservan sus tiempos.
Selecciona una palabra y activa **Posición propia en el nivel** para colocar su
centro con X/Y en la referencia de 1920 × 1080, con origen arriba a la izquierda.
También puedes arrastrarla directamente en la vista de Unity de **Lyrics**.
Al soltarla se guarda la posición. **Esc** cancela el movimiento.
**Escala de palabra** ajusta su tamaño alrededor de ese centro. En YAML puedes
indicar `position: {x: 320, y: 240}` y `scale: 1.5` para un tamaño de 150 %.
Usa **Altura de vista** para ampliar la previsualización o **Vista** para ajustar
la escala de toda la interfaz.

### Importar una partitura con el stem

En **Archivo > Importar partitura con audio…** elige el MusicXML
(o MXL), el instrumento y su audio aislado. También puedes usar el stem ya
cargado en **Multipista**. Ajusta el desfase si la partitura y el audio tienen
distinto punto de inicio. Puedes aplicar el tempo y compás de la partitura o
usar la sincronización del proyecto.

**Analizar partitura y stem** muestra qué ataques del MusicXML llegaron al
borrador y qué compases revisar. **Equilibrado** conserva los ataques con
señal aunque la altura sea dudosa. **Estricto** también filtra por altura
en teclado y guitarra. **Conservar ataques** mantiene los ataques escritos
dentro del audio incluso en silencio, como toques sin cola en esos tramos.
El borrador limita los golpes simultáneos a uno por mano con los controles
predeterminados. Las voces alternan manos por frase, los holds de bajo dejan
espacio para el golpe siguiente. En piano con pentagramas explícitos, el superior
usa la derecha (J/K/L) y el inferior la izquierda (A/S). Cada pentagrama aporta
como máximo una nota por ataque: la melodía superior y el bajo inferior. Los
holds de ambas manos conservan sus finales independientes.
La distribución de teclas se calcula para toda la pista: una altura repetida
conserva su carril y se prioriza distinguir los cambios de nota con las dos o
tres teclas disponibles en cada mano.

La sincronización se contrasta automáticamente con las alturas y los ataques
del stem aislado. Si encuentra un desfase progresivo o cambios de velocidad,
prepara un mapa de tempo estimado. El desfase inicial también se conserva al
adoptar el tempo. Si mantienes el reloj del proyecto, ajusta solo las notas de
la pista importada. Escucha varios tramos antes de aplicar el borrador.

La batería se comprueba con los transitorios de tres bandas de frecuencia,
incluidos controles desplazados y tramos del principio, medio y final. Si el
reloj del proyecto ya coincide con sus golpes, se usa como referencia. Un
patrón repetido no basta para inventar un nuevo mapa de tempo: si los relojes
disponibles no coinciden, se requiere revisión. Al añadir otro instrumento se
conserva el reloj de las pistas existentes, incluso en la generación por MCP.

Si la coincidencia no es suficiente, el panel indica que hay que revisar la
sincronización y pide marcar esa revisión antes de aplicar. Puedes elegir
**Usar únicamente los tiempos escritos** para trabajar con una partitura ya
calibrada. **Aplicar** crea o reemplaza la pista Expert en un solo paso que
puedes deshacer. El análisis por MCP también informa si ajustó los tiempos o
si necesitan revisión.

### Revisar un chart con Gemini web

En **Archivo > Revisar chart con Gemini…**, elige la pista y pulsa
**Copiar instrucción para Gemini**. Pégala en Gemini web, adjunta el stem y,
si la tienes, la partitura. Pega el JSON de respuesta en el editor y pulsa
**Revisar respuesta**.

Usa **Ir al tick** para escuchar cada propuesta en el editor. Puedes marcar
quitar un golpe o cambiarlo de carril, conservando los tiempos y las colas
de las notas restantes. Los puntos dudosos quedan como observaciones.
**Aplicar cambios marcados** ejecuta la corrección en un solo paso reversible.

### Revisar con un agente por MCP

Registra el ejecutable `level_editor_mcp.exe` en Codex. Desde PowerShell, con
los binarios compilados en la carpeta de release:

```powershell
codex mcp add musicgame_chart_editor -- (Resolve-Path ./target/release/level_editor_mcp.exe).Path
```

En el editor, abre **Archivo > Revisar con agente (MCP)…**, elige la pista
y pulsa **Compartir pista**. Si vas a revisar un stem, selecciona su forma de
onda en **Multipista**. El agente puede leer las notas (`leer_chart`), consultar
picos de volumen (`leer_stem`) y enviar una propuesta (`proponer_cambios`).
Los picos orientan sobre actividad y silencios. Para decidir por timbre,
escucha el tramo con **Ir al tick**.

Las propuestas entran al mismo panel de revisión. Marca las que quieras guardar
en el chart y pulsa **Aplicar cambios marcados**. Cerrar la ventana o cambiar de
pista detiene la conexión. Solo se comparte una pista a la vez.

Para generar una pista completa, pulsa **Configurar generación…** en el panel
MCP. Elige el MusicXML y el stem del instrumento, ajusta la comparación y pulsa
**Habilitar generación para el agente**. Comparte la pista y pídele a Codex que
use `generar_pista`. Funciona desde un nivel nuevo. El resultado aparece en
**Importar partitura con audio**, donde puedes revisarlo y aplicarlo.
Repite con los archivos de cada instrumento para completar un nivel multipista.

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
