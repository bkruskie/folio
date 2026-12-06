# Investigación {#research}

Folio guarda cada fuente exactamente como la trajiste, lee su texto y te permite guardar los
pasajes exactos en los que te apoyas. Las afirmaciones dicen qué respalda tu evidencia; los mapas
muestran cómo se conecta todo.

## Importar fuentes {#importing}

![La pestaña Investigación con el menú Importar abierto.](img/start-import.webp)

**Investigación › Importar** (o **Ctrl+O**, o arrastrar archivos a la ventana) admite:

- PDF (con capa de texto, o escaneado y leído con OCR), Word (.docx, .doc), OpenDocument (.odt),
  texto enriquecido (.rtf), diapositivas, hojas de cálculo, CSV, Markdown, texto sin formato, LaTeX
  y JSON;
- imágenes y fotografías de páginas (leídas con OCR);
- páginas web guardadas y páginas capturadas desde tu navegador con Folio Capture;
- archivos de referencias: BibTeX y RIS.

Cada archivo se guarda exactamente como era, con su huella. Un archivo que no se puede importar
aparece en la lista con el motivo: demasiado grande, protegido con contraseña, dañado, o con
extensión .pdf sin ser un PDF.

### Folio Capture {#capture}

Folio Capture es una extensión del navegador que envía una página, una selección o un recorte a
Folio, solo en este equipo. Actívala en **Archivo › Opciones › General › Folio Capture** y vincula la
extensión con el código de seis cifras que muestra Folio. La página llega como un PDF sellado con
su dirección, su título y la fecha en que la capturaste; una selección llega como evidencia
propuesta, que tú decides si aceptas.

## Fuentes {#sources}

Las fuentes son los archivos que lees y citas, cada uno guardado exactamente como lo trajiste. Las
ves en dos lugares: el **Administrador de fuentes**, para ocuparte de todas a la vez, y el **panel
de fuentes** (**Vista › Panel de fuentes**), una lista estrecha junto a la página para elegir una y
leerla.

![El panel de fuentes: cada archivo con su estado, filtros y detalles.](img/research-sources.webp)

### El Administrador de fuentes {#source-manager}

![El Administrador de fuentes: cada fuente con sus comprobaciones y, al lado, las acciones de la elegida.](img/research-manager.webp)

**Investigación › Fuentes** (también Referencias › Administrar fuentes) abre el Administrador de
fuentes: una tabla de todas las fuentes con su año, sus seis comprobaciones de cita, dónde se usan
y cuándo las leíste por última vez. Ordena por cualquier columna y filtra por palabras, por tipo o
por lo que queda por hacer (datos por comprobar, sin citar, posibles duplicados, advertencias). Las
flechas recorren la tabla; **Intro** usa el control de una celda.

Junto a la tabla, la fuente elegida muestra sus acciones (Leer, Editar datos, Citar en el cursor,
Fusionar con…), sus seis pasos explicados, cada lugar del trabajo donde se usa y su **registro de
lectura**: veces que se abrió, páginas vistas, resaltados, notas y evidencias, según el registro.
El tiempo con una fuente abierta nunca cuenta como lectura.

Puedes comprobar los datos de varias fuentes a la vez (Folio enumera cada valor sin comprobar y tú
marcas lo que ya comprobaste) y exportar las fuentes como BibTeX, RIS, CSL-JSON o una lista con
formato.

### Posibles duplicados {#duplicates}

El Administrador de fuentes propone fuentes que parecen la misma obra: el mismo DOI, el mismo ISBN,
o el mismo título del mismo primer autor y año. Folio nunca fusiona por su cuenta. **Fusionar con…**
te deja elegir qué fuente conservar y qué datos que faltan tomar de la otra; las evidencias y las
citas pasan a la fuente conservada, el trabajo recibe una versión nueva y la fuente fusionada sigue
en el registro.

### Detalles de la fuente {#source-details}

**Investigación › Detalles de la fuente** muestra los datos que necesita una cita: autores, título,
fecha, editorial o revista, DOI, ISBN, páginas y dirección. Folio completa lo que puede detectar en
el archivo e indica de dónde salió cada valor (**Del archivo**, **Escrito por ti**, **Sugerido por
el asistente**). Un valor que falta o es dudoso se muestra como ausente, nunca inventado. Compara
cada valor con el original y elige **Verificar**; un valor que cambias queda sin verificar hasta
que lo compruebes.

## Leer una fuente {#reading}

![Una fuente abierta junto al trabajo, con la evidencia guardada en el panel lateral.](img/research-reader.webp)

**Investigación › Leer la fuente** abre la fuente en el centro con el panel de evidencias al lado.
Usa los botones de página, busca dentro de la fuente y ajusta el zoom. **Vista › Dividir** muestra
el trabajo y la fuente lado a lado.

### Resaltar {#highlighting}

Selecciona palabras en una fuente. La barra que aparece las guarda como evidencia o las resalta.
Haz clic en un resaltado para cambiar su color, añadirle una nota, convertirlo en evidencia o
quitarlo (al quitarlo, el registro conserva el hecho de que existió).

### Significado de los colores {#highlight-meanings}

Cada uno de los cinco colores significa algo, y las muestras llevan el nombre de su significado:
**Idea clave** (dorado), **De acuerdo** (salvia), **En desacuerdo** (rosa), **Pregunta** (celeste)
y **Definición** (lila). Puedes cambiar el nombre de cualquiera para este proyecto desde el
Administrador de fuentes; un nombre vacío vuelve al predeterminado. El registro de lectura cuenta
los resaltados por significado.

### OCR {#ocr}

Una página escaneada o una fotografía no tiene texto propio, así que Folio la lee con OCR
(Tesseract, en este equipo). El texto de OCR es menos seguro que una capa de texto, por eso la
evidencia tomada de él dice **OCR** y te pide compararla con la imagen antes de apoyarte en ella
palabra por palabra.

### Glass Screen {#glass-screen}

En imágenes, gráficos y páginas PDF, **Glass Screen** te permite arrastrar sobre una zona y
guardarla como evidencia de figura. Cada figura mantiene separadas tres capas: lo que Folio leyó de
sus píxeles (**observado**), tu propia descripción (**declarado**) y lo que dice un modelo de visión
(**sugerido**, nunca un hecho). Solo un número que Folio leyó en la figura, y que tú confirmaste,
puede respaldar un dato estadístico.

## Evidencia {#evidence}

La evidencia es un pasaje en el que te apoyas, guardado con su lugar exacto: página, líneas y
caracteres. Tipos: **Cita textual**, **Paráfrasis**, **Dato estadístico**, **Figura** y **Tu
observación** (tus propias palabras, no de una fuente). Una cita textual se comprueba palabra por
palabra con la fuente; el panel dice **Encontrada palabra por palabra** o **No está en la fuente**.

La evidencia que proponen el asistente o Folio Capture te espera: no cuenta para nada hasta que la
aceptas.

## Afirmaciones {#claims}

![El panel de afirmaciones con una afirmación y su evidencia.](img/research-claims.webp)

Una afirmación es algo que dice tu trabajo. Elige **Investigación › Afirmaciones**, escríbela,
elige su tipo (cita, paráfrasis, hallazgo, interpretación, síntesis, argumento, hipótesis y otros)
y vincula la evidencia que la respalda. Folio muestra la situación de cada afirmación: respaldada,
discutida, provisional o con vacíos. Las afirmaciones pueden respaldarse, cuestionarse, matizarse o
apoyarse unas en otras.

## Mapas {#maps}

![El mapa de argumentos.](img/research-maps.webp)

**Investigación › Mapas** dibuja tu proyecto de cinco maneras: el **mapa de argumentos** (las
afirmaciones y cómo se relacionan), el **mapa de evidencias** (qué fuentes respaldan qué
afirmaciones), el **mapa de fuentes** (las fuentes y las secciones del trabajo), el **mapa de
conocimiento** (conceptos y conexiones) y la **cronología de contribuciones**. Haz clic en
cualquier elemento de un mapa para ir a él. Arrastra entre dos elementos para trazar un vínculo
(tú eliges de qué tipo).

### Análisis {#insights}

**Investigación › Análisis** muestra el proyecto en cifras y listas, todo leído del registro:
fuentes leídas, evidencia guardada, sesiones de trabajo, la cronología, el uso de IA y el
aprendizaje. Nada se estima.

## Aprendizaje {#learning}

Marca una palabra o expresión como **Concepto** cuando te la encuentres (**Investigación ›
Concepto**, o selecciónala en una fuente). Añade tu propia definición cuando estés listo; las
definiciones anteriores se conservan, así puedes ver cómo cambió tu comprensión. **Pregunta**
registra algo de lo que no estás seguro. **Mostrar conceptos** subraya en el trabajo los conceptos
marcados.

### Revisión del aprendizaje {#learning-review}

**Investigación › Revisión del aprendizaje** te muestra lo que has aprendido hasta ahora: conceptos
encontrados y definidos, preguntas aún abiertas, conexiones entre fuentes y tus propias
reflexiones. Es una ayuda para aprender, nunca una calificación.

## Consulta: diccionario, sinónimos, enciclopedia {#reference}

**Investigación › Consulta** busca una palabra en el diccionario y en el diccionario de sinónimos,
y en una enciclopedia sin conexión si instalaste una (un archivo ZIM). **Sinónimos** ofrece
palabras para la seleccionada. Nada se consulta en línea.

## Buscar en todo {#search}

![Buscar en todo: resultados agrupados por tipo.](img/research-search.webp)

**Inicio › Buscar en todo** (**Ctrl+Mayús+E**) busca a la vez en el trabajo y sus versiones
anteriores, las notas, los resaltados, la evidencia, las afirmaciones, los comentarios, los
conceptos, el texto y los datos de las fuentes, las capturas y las conversaciones con el asistente.
Pon una frase entre "comillas" para buscarla exacta. Los resultados se agrupan por tipo; ↑ y ↓ los
recorren e **Intro** abre uno exactamente donde se encontró.
