<h1 align="center">Macronaut: kostenloser Autoclicker und Makro-Recorder für Windows</h1>

<p align="center"><a href="../README.md">English</a> · <a href="README.fr.md">Français</a> · <b>Deutsch</b> · <a href="README.es.md">Español</a></p>

<p align="center"><b>Ein Open-Source-Autoclicker, der auf den Bildschirm reagiert.</b><br>
Nimm deine Klicks und Tastenanschläge auf oder zeichne ein Skript: warten, bis
etwas erscheint, dort klicken, wo es wirklich ist, und weitermachen, wenn es
nicht erscheint. In jeder Windows-Anwendung, ohne Code zu schreiben.</p>

<h3 align="center">
  <a href="https://github.com/gtjevptje/Macronaut/releases/latest/download/Macronaut.exe">⬇&nbsp;&nbsp;Macronaut für Windows herunterladen</a>
  <br><sub>Beim ersten Start zeigt Windows <b>„Der Computer wurde durch Windows geschützt“</b>:
  klicke auf <b>Weitere Informationen → Trotzdem ausführen</b>.
  Das macht Windows bei jeder nicht signierten Anwendung.</sub>
</h3>

<p align="center"><i>Eine einzige 17-MB-Datei, geschrieben in Rust. Keine Installation nötig,
kein Konto, nichts weiter zu installieren. Sie aktualisiert sich selbst.</i></p>

<p align="center"><img alt="Ein Macronaut-Skript läuft auf der Arbeitsfläche, mit geöffnetem Protokoll" src="hero.png" width="100%"></p>

> **Die Anwendung selbst ist auf Englisch.** Diese Seite ist eine übersetzte
> Zusammenfassung; maßgeblich ist das [vollständige englische README](../README.md).

## Was es kann

- **Ein einfacher Autoclicker.** Öffne unten links das Auto-clicker-Panel:
  Intervall, Maustaste, Anzahl der Wiederholungen, Position. Start oder F8
  drücken, fertig.
- **Fertige Beispielskripte.** Ein Autoclicker, ein Skript, das deinen PC mit
  kleinen Mausbewegungen wach hält, und Star Macronaut, eine kurze Demo, die
  sich durch Lesen des Bildschirms auf einer Webseite zurechtfindet.
- **Ein Makro-Recorder.** Nimm Klicks, Tasten, Scrollen und Ziehen auf: alles
  landet als bearbeitbare Schritte auf der Arbeitsfläche, Pausen als
  Wait-Schritte.
- **Es reagiert auf den Bildschirm.** Warte auf ein Bild, einen Text (gelesen
  mit der OCR von Windows) oder eine Pixelfarbe und klicke dort, wo es gefunden
  wurde, nicht an einer Koordinate, die gestern noch stimmte.
- **Es entscheidet.** Jede Erkennung hat einen Zweig „gefunden“ und einen Zweig
  „nicht gefunden“, dazu Schleifen, Variablen und Sprünge.
- **Tastatur und Maus in einem Skript.** Halte eine Taste gedrückt, während die
  Maus klickt; am Ende wird alles losgelassen.
- **Es erreicht Programme, die normale Eingaben ignorieren.** Mehrere
  wählbare Eingabewege, darunter ein Kernel-Treiber, den Spiele als echte
  Tastatur sehen.
- **Globales Tastenkürzel** zum Starten und Stoppen, und verschiedene Skripte
  auf verschiedenen Tasten.

## Kostenlos, komplett

Keine Testversion, kein Wasserzeichen, kein Konto, keine Werbung und keine
Grenze dafür, was ein Skript kann.

## Häufige Fragen

### Ist es wirklich kostenlos?

Ja, alles. Nichts läuft ab, und nichts nervt dich.

### Warum Rust?

Ein Werkzeug, das für dich Tasten drückt, sollte klein, schnell und leicht zu
prüfen sein. Version 2.3 war Python, verpackt in eine 78-MB-Datei; 2.5 ist
dieselbe Anwendung, von Grund auf in Rust neu geschrieben, in einer einzigen
17-MB-Datei. Deine Skripte und Einstellungen bleiben: Sie werden beim ersten
Start einmal umgewandelt, die Originale bleiben in einem Sicherungsordner.

### Warum sagt Windows, es sei unsicher?

Weil die Datei noch nicht signiert ist. SmartScreen warnt bei jeder neuen
ausführbaren Datei, die es nicht kennt. Du musst mir nicht aufs Wort glauben:
Der gesamte Quellcode liegt in diesem Repository.

### Funktioniert es in Spielen?

Oft, ja. Lies aber zuerst die Warnung unten.

### Ist es Open Source?

Ja, komplett, unter der GNU GPL v3. Du kannst den Code lesen, ändern und mit
`cargo` selbst bauen.

## Datenschutz

Kein Konto. Skripte laufen nur auf deinem PC. Was ihn verlassen kann: die
Update-Prüfung; eine anonyme Zählung, wie viele Kopien pro Tag und pro Woche
genutzt werden (ein winziger Download, ohne Kennung, abschaltbar unter
Settings › Privacy); und Absturzberichte, nur wenn du zustimmst. Details in der
[Datenschutzerklärung](https://gtjevptje.github.io/Macronaut/privacy.html) (auf Englisch).

## Warnung

Macronaut sendet echte Tastatur- und Mauseingaben. **Viele Online-Spiele und
-Dienste verbieten Automatisierung in ihren Nutzungsbedingungen, und du kannst
dadurch dein Konto verlieren.** Lies vorher ihre Regeln. Keinerlei Garantie;
siehe die [Lizenz](../LICENSE).

## Ein Problem, eine Idee?

[Öffne ein Issue](https://github.com/gtjevptje/Macronaut/issues/new/choose)
(am liebsten auf Englisch). Es ist das Projekt einer einzelnen Person.

<p align="center"><sub>Wenn Macronaut dir hilft, hilft ein ⭐ auf diesem
Repository anderen, es zu finden.</sub></p>

<p align="center">
  <a href="https://github.com/gtjevptje/Macronaut/releases/latest/download/Macronaut.exe"><b>⬇&nbsp;&nbsp;Macronaut für Windows herunterladen</b></a>
  &nbsp;·&nbsp; <a href="https://gtjevptje.github.io/Macronaut/">Website</a>
  &nbsp;·&nbsp; <a href="../README.md">Vollständiges README (Englisch)</a>
</p>
