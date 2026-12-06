<h1 align="center">Macronaut: auto clicker gratuito y grabador de macros para Windows</h1>

<p align="center"><a href="../README.md">English</a> · <a href="README.fr.md">Français</a> · <a href="README.de.md">Deutsch</a> · <b>Español</b></p>

<p align="center"><b>Un auto clicker de código abierto que reacciona a la pantalla.</b><br>
Graba tus clics y pulsaciones, o dibuja un script: esperar a que algo aparezca,
hacer clic donde realmente está y seguir adelante si no aparece. En cualquier
aplicación de Windows, sin escribir código.</p>

<h3 align="center">
  <a href="https://github.com/gtjevptje/Macronaut/releases/latest/download/Macronaut.exe">⬇&nbsp;&nbsp;Descargar Macronaut para Windows</a>
  <br><sub>La primera vez, Windows muestra <b>«Windows protegió su PC»</b>:
  haz clic en <b>Más información → Ejecutar de todas formas</b>.
  Windows hace esto con cualquier aplicación sin firmar.</sub>
</h3>

<p align="center"><i>Un solo archivo de 17 MB, escrito en Rust. No hace falta instalar nada,
sin cuenta. Se actualiza solo.</i></p>

<p align="center"><img alt="Un script de Macronaut ejecutándose en el lienzo, con el registro abierto" src="hero.png" width="100%"></p>

> **La aplicación en sí está en inglés.** Esta página es un resumen traducido;
> el [README completo en inglés](../README.md) es la referencia.

## Qué hace

- **Un auto clicker sencillo.** Abre el panel Auto-clicker abajo a la izquierda:
  intervalo, botón del ratón, número de repeticiones, posición. Pulsa Start o
  F8 y listo.
- **Scripts de ejemplo ya preparados.** Un auto clicker, uno que mantiene tu PC
  despierto con pequeños movimientos del ratón, y Star Macronaut, una breve
  demostración que se orienta en una página web leyendo la pantalla.
- **Un grabador de macros.** Graba clics, teclas, desplazamiento y arrastres:
  todo llega al lienzo como pasos que puedes editar, y las pausas como pasos
  Wait.
- **Reacciona a la pantalla.** Espera una imagen, un texto (leído con el OCR
  de Windows) o el color de un píxel, y haz clic donde se encontró, no en una
  coordenada que ayer era la correcta.
- **Decide.** Cada detección tiene una rama «encontrado» y otra «no
  encontrado», con bucles, variables y saltos.
- **Teclado y ratón en el mismo script.** Mantén una tecla pulsada mientras el
  ratón hace clic; al final todo se suelta.
- **Llega a programas que ignoran la entrada normal.** Varios modos de envío a
  elegir, incluido un controlador del kernel que los juegos ven como un teclado
  real.
- **Atajo global** para iniciar y detener, y scripts distintos en teclas
  distintas.

## Gratis, todo

Sin versión de prueba, sin marca de agua, sin cuenta, sin publicidad y sin
límite a lo que puede hacer un script.

## Preguntas frecuentes

### ¿De verdad es gratis?

Sí, todo. Nada caduca y nada te insiste.

### ¿Por qué Rust?

Una herramienta que pulsa teclas por ti debe ser pequeña, rápida y fácil de
comprobar. La versión 2.3 era Python empaquetado en un archivo de 78 MB; la 2.5
es la misma aplicación reescrita desde cero en Rust, en un solo archivo de
17 MB. Tus scripts y ajustes se conservan: se convierten una vez en el primer
arranque y los originales se guardan en una carpeta de copia de seguridad.

### ¿Por qué Windows dice que no es seguro?

Porque el archivo aún no está firmado. SmartScreen avisa con cualquier
ejecutable nuevo que no conoce. No tienes que fiarte de mi palabra: todo el
código fuente está en este repositorio.

### ¿Funciona en juegos?

A menudo, sí. Pero lee primero la advertencia de abajo.

### ¿Es de código abierto?

Sí, entero, bajo la licencia GNU GPL v3. Puedes leer el código, cambiarlo y
compilarlo tú mismo con `cargo`.

## Privacidad

No hay cuentas. Los scripts se ejecutan solo en tu PC. Lo que puede salir de
él: la comprobación de actualizaciones; un recuento anónimo de cuántas copias se
usan cada día y cada semana (una descarga diminuta, sin identificador, se
desactiva en Settings › Privacy); y los informes de errores, solo si los
aceptas. Detalles en la
[política de privacidad](https://gtjevptje.github.io/Macronaut/privacy.html) (en inglés).

## Advertencia

Macronaut envía entradas reales de teclado y ratón. **Muchos juegos y servicios
en línea prohíben la automatización en sus condiciones de uso, y puedes perder
tu cuenta.** Lee sus normas antes. Sin garantía de ningún tipo; consulta la
[licencia](../LICENSE).

## ¿Un problema, una idea?

[Abre un issue](https://github.com/gtjevptje/Macronaut/issues/new/choose)
(mejor en inglés). Es el proyecto de una sola persona.

<p align="center"><sub>Si Macronaut te resulta útil, una ⭐ en este
repositorio ayuda a que otras personas lo encuentren.</sub></p>

<p align="center">
  <a href="https://github.com/gtjevptje/Macronaut/releases/latest/download/Macronaut.exe"><b>⬇&nbsp;&nbsp;Descargar Macronaut para Windows</b></a>
  &nbsp;·&nbsp; <a href="https://gtjevptje.github.io/Macronaut/">Sitio web</a>
  &nbsp;·&nbsp; <a href="../README.md">README completo (inglés)</a>
</p>
