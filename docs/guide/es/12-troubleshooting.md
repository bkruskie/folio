# Solución de problemas {#troubleshooting}

## Abrir Folio por primera vez {#trouble-unsigned}

Folio es gratuito y sus descargas no están firmadas con un certificado de pago, así que tu sistema
muestra un aviso la primera vez que lo abres. El aviso se debe a la falta de firma, no a nada que
haga Folio. Comprueba primero el archivo (más abajo) y después:

- **Windows**: SmartScreen dice «Windows protegió su PC». Elige **Más información** y después
  **Ejecutar de todas formas**.
- **macOS**: arrastra Folio a Aplicaciones; luego haz clic con el botón derecho (o Control-clic)
  sobre él, elige **Abrir** y otra vez **Abrir**. También puedes intentar abrirlo una vez y después
  elegir **Abrir igualmente** en **Ajustes del Sistema › Privacidad y seguridad**. En Terminal,
  `xattr -dr com.apple.quarantine /Applications/Folio.app` hace lo mismo.
- **Linux**: haz ejecutable el AppImage (`chmod +x Folio_*.AppImage`, o marca «Permitir ejecutar el
  archivo como un programa» en sus propiedades) y ábrelo.

### Comprobar la descarga {#trouble-checksum}

Cada versión publicada incluye además un archivo llamado `SHA256SUMS`: una línea por descarga, con
su huella SHA-256 y su nombre. Guárdalo en la misma carpeta que tu descarga y después:

- Linux: `sha256sum -c SHA256SUMS --ignore-missing`
- macOS (Terminal): `shasum -a 256 -c SHA256SUMS --ignore-missing`
- Windows (PowerShell): `Get-FileHash` seguido del nombre del archivo; compara el resultado con la
  línea de ese archivo en `SHA256SUMS` (PowerShell lo muestra en mayúsculas; es el mismo).

**OK**, o la misma huella, significa que el archivo es exactamente el que publicó la compilación.
Si no, vuelve a descargarlo y no lo abras.

## Un archivo no se importó {#trouble-import}

Folio enumera cada archivo que no pudo importar, con el motivo:

- **Protegido con contraseña**: guarda o imprime una copia sin protección e importa esa.
- **Dañado o incompleto**: vuelve a descargarlo.
- **Con extensión .pdf, pero no es un PDF**: probablemente sea un archivo de Word o una página web;
  cámbiale el nombre o ábrelo en el programa que lo creó y guárdalo como PDF.
- **Mayor de 256 MB**: divídelo o importa solo los capítulos que necesitas.
- **Un tipo que Folio aún no sabe leer**: guárdalo como PDF o Word.

## Una página escaneada no tiene texto {#trouble-ocr}

Folio lee las páginas escaneadas y las fotografías con OCR en este equipo. Si una página sigue sin
mostrar texto, puede que la imagen sea demasiado pequeña o esté borrosa: escanea a 300 ppp o
fotografíala con buena luz. Compara el texto de OCR con la imagen antes de citarlo.

## «Sin guardar» {#trouble-saving}

Si Folio no puede guardar, la barra de estado dice **Sin guardar** junto a **Volver a intentarlo**.
Tus palabras siguen en la página. Comprueba que el disco no esté lleno y que la carpeta del
proyecto siga ahí (por ejemplo, que no se haya retirado una memoria USB). Si Folio se cerró de forma
inesperada, vuelve a abrirse con el trabajo tal como se guardó por última vez y el registro intacto.

## El asistente no responde {#trouble-assistant}

![Modelos: el estado de cada modelo y una prueba.](img/assistant-models.webp)

Abre **Modelos** en el panel del asistente. Indica si hay un modelo configurado, si está en marcha
y qué falló. Causas frecuentes: no se eligió ningún archivo de modelo, el modelo es demasiado grande
para la memoria de este equipo, u Ollama o LM Studio no están en marcha. **Probar** comprueba la
conexión. Todo lo demás de Folio funciona sin modelo.

## Folio Capture no se conecta {#trouble-capture}

En **Archivo › Opciones › Folio Capture**, comprueba que Capture esté activado. Si el panel dice
que el puerto está ocupado, otro programa está usando la dirección de Folio; ciérralo y vuelve a
intentarlo (no se muestra ningún código de vinculación hasta que Folio tiene el puerto). Vuelve a
vincular la extensión si la reinstalaste.

## El registro dice «alterado» {#trouble-record}

Si el escudo muestra que el registro se alteró en un evento, algo cambió los archivos del proyecto
fuera de Folio (restaurar una copia de seguridad antigua sobre una copia más reciente, un programa
de sincronización o una edición). Folio muestra dónde se rompe la cadena. Restaura el proyecto desde
una copia de seguridad (**Archivo › Archivos y copias de seguridad**) o déjalo como está y
explícalo; Folio no lo oculta.

## La ventana es demasiado pequeña o el texto demasiado grande {#trouble-display}

**Archivo › Opciones › Accesibilidad** ajusta el tamaño del texto de la interfaz (90–200 %), el
tamaño de la página en pantalla, el contraste, una fuente de lectura (Atkinson Hyperlegible), los
enlaces subrayados y las zonas de clic más grandes. La cinta se encoge para caber en ventanas
estrechas; **Ctrl+F1** la pliega.

## El idioma de la interfaz {#trouble-language}

**Archivo › Opciones › Accesibilidad › Idioma de la interfaz** elige inglés o español, o igual que
el sistema. El idioma del propio trabajo (para la ortografía) es aparte: **Revisar › Idioma**.

## Obtener ayuda {#trouble-help}

- **F1** abre esta guía; escribe en su cuadro de búsqueda.
- **Ctrl+K** encuentra cualquier acción por su nombre.
- **Ayuda › Recorrido** muestra la ventana parte por parte.
