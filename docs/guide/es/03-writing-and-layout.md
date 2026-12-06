# Escritura y diseño {#writing}

El trabajo es una página real: márgenes, encabezados y pies de página, números de página, portada,
tablas, figuras, notas al pie, ecuaciones y código. Lo que ves es lo que recibirán Word o el PDF.

## Escribir y guardar {#typing}

Haz clic en la página y escribe. Folio guarda un momento después de que dejas de escribir y al
cerrar la ventana; la barra de estado dice **Guardado**. Si Folio no pudo guardar, dice **Sin
guardar** y ofrece **Volver a intentarlo**. **Ctrl+Z** deshace y **Ctrl+Y** rehace. El texto
pegado desde otro lugar conserva sus palabras, pero no sus fuentes, colores ni imágenes de la web,
y el registro anota que se pegó.

## Estilos {#styles}

![Inicio › Estilos: Normal, Título, Título 1–3, Cita en bloque y más.](img/writing-styles.webp)

Usa **Inicio › Estilos** para los títulos y las citas, en lugar de agrandar el texto a mano. Los
estilos dan al trabajo su esquema, su tabla de contenido y una exportación correcta. El iniciador
↘ cambia un estilo en todo el trabajo. **Disposición › Estilo** muestra las normas de tu estilo de
cita (en APA 7: márgenes de 1 pulgada, doble espacio, fuente de 12 puntos) y las aplica en un solo
paso.

## Configurar página {#page-setup}

![El menú Disposición › Márgenes abierto.](img/writing-page-setup.webp)

**Disposición** tiene **Márgenes**, **Orientación**, **Tamaño**, **Columnas**, **Saltos** y
**Números de línea**. El iniciador ↘ abre Configurar página con todos los ajustes a la vez.
**Vista › Regla** muestra una regla sobre la página; arrastra sus marcadores para fijar las
sangrías.

### Guiones {#hyphenation}

**Disposición › Guiones ▾** elige **Ninguno** (las palabras nunca se dividen; es lo
predeterminado) o **Automático** (las palabras largas se dividen al final de la línea donde el
inglés lo permite, lo que iguala el texto justificado). **No dividir con guiones este párrafo**
mantiene entero el párrafo donde está el cursor, sea cual sea la opción, como la opción de párrafo
de Word.

- El trabajo se divide mientras escribes, en su idioma (inglés de EE. UU. o del Reino Unido en
  **Revisar › Idioma**).
- DOCX activa la división automática de Word (y conserva tus excepciones de párrafo); una página
  web se divide en el navegador de quien la lee.
- La exportación a PDF todavía no divide palabras: allí las palabras pasan enteras a la línea
  siguiente, así que un PDF justificado puede tener espacios más anchos que el trabajo en pantalla.

## Encabezados, pies y números de página {#headers-footers}

**Insertar › Encabezado**, **Pie de página** y **Número de página** editan lo que se repite en cada
página. El titulillo y los números de página de APA salen del estilo del trabajo y de los datos de
la portada; puedes cambiarlos.

## Portada {#title-page}

![La portada mostrada encima del trabajo.](img/writing-title-page.webp)

**Insertar › Portada** completa una portada con los datos del proyecto: título, autor, asignatura,
docente y fecha (APA y Chicago usan portada; MLA pone un encabezado en la primera página). Se
muestra encima del trabajo como página 1. Elige **Editar la portada** para cambiar sus datos.

## Tablas {#tables}

![Una tabla con la pestaña contextual Tabla.](img/writing-table.webp)

**Insertar › Tabla** dibuja una cuadrícula: elige las filas y las columnas. Mientras el cursor está
en la tabla, la pestaña **Tabla** añade y quita filas y columnas, combina celdas y define la fila de
encabezado. Dale a la tabla una descripción para que quede numerada y en la lista
(**Referencias › Índice de tablas**).

## Figuras {#figures}

**Insertar › Figura** coloca una imagen de tus fuentes o de una página capturada. Escribe un
**texto alternativo** para quienes no pueden verla: lo que muestra la imagen que importa para tu
argumento. La lectura que un modelo hace de una imagen se ofrece solo como sugerencia; entra en el
texto alternativo únicamente si tú la copias. El crédito de la figura sale de su fuente.

## Ecuaciones {#equations}

![Una ecuación destacada y un bloque de código en el trabajo.](img/writing-equation.webp)

**Insertar › Ecuación** añade una ecuación destacada o en la línea, escrita en LaTeX (por ejemplo,
`\frac{a}{b}`), con fórmulas comunes listas para insertar. Una ecuación con errores dice qué está
mal, por ejemplo «A { le falta su }». Ponle una etiqueta a una ecuación para remitir a ella
(**Ref. ecuación**).

Mientras el cursor está en una ecuación, la pestaña **Ecuación** muestra las estructuras de Word
—fracción, índice, radical, integral, operador grande, paréntesis, función, acento, límite y
logaritmo, operador y matriz—, cada una como un botón con su imagen. Su menú muestra cada variante
dibujada tal como se imprimirá; elige una para añadirla. **Ecuación ▾** trae ecuaciones comunes
(fórmula cuadrática, teoremas de Pitágoras y del binomio, media y desviación típica, y más).

## Química y unidades {#equations-units}

Escribe la química al estilo de mhchem: `\ce{2H2 + O2 -> 2H2O}` imprime los símbolos de los
elementos en redonda, los subíndices, las cargas (`\ce{SO4^2-}`), los estados (`\ce{NaCl(aq)}`) y
las flechas de reacción con condiciones (`\ce{CaCO3 ->[\Delta] CaO + CO2 ^}`). Escribe las
magnitudes al estilo de siunitx: `\SI{9.81}{m/s^2}` o `\qty{25}{\celsius}` dejan un espacio fino
entre el número y la unidad, `\num{12345.6}` agrupa las cifras y `\num{6.022e23}` escribe la
potencia de diez. Las galerías **Química** y **Unidades** de la pestaña Ecuación traen ejemplos
listos. Word, el PDF y la página web los imprimen tal como los muestra el editor.

El editor de ecuaciones compara las unidades de las magnitudes que se suman o se igualan. Si
`\SI{5}{kg} + \SI{3}{m}` suma una masa y una longitud, lo indica en **Unidades que conviene
revisar**. Es solo una sugerencia: Folio nunca cambia tu ecuación.

## Gráficos a partir de tablas {#charts}

Pon el cursor en una tabla y elige **Tabla › Gráfico** y después barras, líneas o dispersión. El
gráfico se coloca bajo la tabla como figura numerada. Se dibuja con los números de la tabla y se
actualiza al editarlos; las celdas vacías son huecos, nunca ceros. Ponle un título y títulos de los
ejes en el propio gráfico. Las exportaciones lo imprimen como imagen con su etiqueta, su título y
una nota que nombra la tabla de origen («Datos de Tabla 2»). Si borras la tabla, el gráfico lo dice
en lugar de mostrar números antiguos.

## Código {#code}

**Insertar › Código** añade un bloque de código con resaltado para muchos lenguajes. Los bloques de
Python, R y Julia se pueden **ejecutar** en este equipo dentro de un entorno aislado: sin red y
escribiendo solo en la carpeta propia de la ejecución. La salida y la huella del código quedan en
el registro. Folio nunca descarga un intérprete; usa el que tú instalaste.

Elige el lenguaje en el bloque (o en **Código › Lenguaje**) para su resaltado y activa o desactiva
los **Números de línea**. **Poner en el texto**, junto a la salida impresa, la pone en el trabajo
como palabras normales que puedes editar; tu registro las anota como salida de esa ejecución.

## Lean {#lean}

**Insertar › Prueba en Lean** añade un bloque de Lean 4. Si Lean (mediante elan) está instalado en
este equipo, Folio puede comprobar la prueba y registrar el resultado. Si no está instalado, Folio
lo dice claramente y no registra nada como comprobado.

## Notas al pie, vínculos y comentarios {#footnotes}

**Insertar › Nota al pie** (o **Referencias › Insertar nota al pie**) añade una nota numerada al pie
de la página; **Referencias › Insertar nota al final** la reúne al final (consulta
[Notas al final](#endnotes)). **Insertar › Vínculo** vincula un texto a un título, un marcador o una dirección web.
**Insertar › Comentario** deja un comentario en el margen, junto al texto; consulta
[Comentarios en el margen](#comments).

## Versiones y comparación {#versions}

**Revisar › Versiones** muestra las versiones anteriores del trabajo. Abre una para leerla,
usa **Comparar** para verla junto a la de hoy o recupérala (antes se guarda el texto actual como versión, así que no
se pierde nada).
