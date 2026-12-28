# Cut Smithy

**Videos schneiden und verbinden, ohne Qualität zu verlieren.** Für macOS, Windows und Linux, auf Deutsch und Englisch.

[English](README.md) · Deutsch

![Cut Smithy](assets/screenshot.webp)

## Was die App kann

- **Einfach:** eine Datei ablegen, Anfang und Ende setzen, exportieren. Mehrere Dateien werden verbunden.
- **Erweitert:** mehrere Abschnitte auf einer Zeitleiste, einzeln oder verbunden gespeichert, mit Auswahl der Ton- und Untertitelspuren.
- **Automatisch teilen:** findet Szenenwechsel, Schwarzbild und Stille oder teilt in gleiche Teile.
- **Genaue Schnitte:** Nur die wenigen Bilder am Schnitt werden neu berechnet, der Rest wird unverändert kopiert.
- **Verbinden:** ganze Dateien oder Teile verschiedener Videos, in beliebiger Reihenfolge.
- **Untertitel** aus der Sprache im Video, und **Nach Text schneiden**: Wörter aus dem Text entfernen, und sie verschwinden aus dem Video.
- **Untertitel bearbeiten:** Der Bereich **Untertitel** berichtigt Text und Zeiten, zum Beispiel nach einem Export mit **Untertitel bearbeiten**. Danach als `.srt`-Datei speichern oder fest ins Bild zeichnen. Das geöffnete Video bleibt unverändert.
- **Drehen** ohne Qualitätsverlust, Einzelbild als PNG speichern, Wellenform des Tons unter den Abschnitten.
- **Projekte:** Video, Abschnitte, Liste und Einstellungen in einer `.cutforge`-Datei speichern. Die Videos selbst stecken nicht darin.

## Download

Die Datei für das eigene System steht unter [Neueste Version](https://github.com/JustSomeInu/cut-smithy/releases/latest). Alles Nötige ist enthalten.

| System | Datei |
| --- | --- |
| macOS (Apple-Chip) | `Cut-Smithy_<Version>_aarch64.dmg` |
| Windows (64 Bit) | `Cut-Smithy_<Version>_x64-setup.exe` |
| Linux (64 Bit) | `Cut-Smithy_<Version>_amd64.AppImage` |

Der [Smithy Hub](https://github.com/JustSomeInu/smithy-hub/releases/latest) installiert und aktualisiert alle Smithy-Apps an einem Ort.

Zum Prüfen eines Downloads `SHA256SUMS.txt` von derselben Seite daneben legen und
`sha256sum -c --ignore-missing SHA256SUMS.txt` ausführen (macOS: `shasum -a 256 -c --ignore-missing SHA256SUMS.txt`).
Unter Windows das Ergebnis von `Get-FileHash <Datei>` in PowerShell mit der Liste vergleichen.

### Erster Start

Die Apps sind nicht mit einem bezahlten Zertifikat signiert, deshalb warnen macOS und Windows einmal.

- **macOS:** Die App öffnen und die Warnung schließen. Dann unter **Systemeinstellungen → Datenschutz & Sicherheit**
  bis zum Hinweis auf Cut Smithy blättern und **Dennoch öffnen** wählen.
- **Windows:** Erscheint SmartScreen, **Weitere Informationen** und dann **Trotzdem ausführen** wählen.
- **Linux:** Die `.AppImage` ausführbar machen (Dateieigenschaften oder `chmod +x`) und starten.

### Aktualisieren

Die neue Version über die alte installieren: die neue `-setup.exe` ausführen, die App in den Programmen ersetzen oder
die `.AppImage` austauschen. Einstellungen bleiben erhalten.

## So geht es

**Schneiden**

1. Ein Video ins Fenster ziehen.
2. An die Stelle gehen, an der der Teil beginnt, und **Anfang setzen** (`I`) drücken, am Schluss **Ende setzen** (`O`).
3. Der Pfad unter **Speichern in** ändert den Zielordner; sonst landet das Ergebnis neben dem Original. Dann **Schnitt exportieren** drücken.

**Verbinden:** den Bereich **Verbinden** öffnen, Clips hinzufügen und in die richtige Reihenfolge ziehen. Die App sagt,
ob sie verlustfrei zusammenpassen oder erst umgewandelt werden müssen.

**Untertitel berichtigen**

1. Den Bereich **Untertitel** öffnen und das Video hineinziehen. Hat es noch keine Untertitel, **Aus Sprache erstellen** drücken.
2. Einen Untertitel anklicken, den Text berichtigen und Beginn und Ende eintippen, mit den Pfeilknöpfen setzen oder auf der Zeitleiste ziehen.
3. **Eigene Datei** oder **Fest im Bild** wählen und speichern.

## Einstellungen erklärt

**Einfach** macht einen Schnitt oder verbindet Clips. **Erweitert** bringt mehrere Abschnitte und die Auswahl unten.

### Export

| Einstellung | Bedeutung |
| --- | --- |
| Speichern in | Der Ordner für Ergebnisse. Anfangs **Neben dem Original**. |
| Container | Die Dateiart. **Wie Original** ist am sichersten. **MP4** läuft fast überall, **MKV** nimmt fast alles auf, **M4A** und **MKA** sind nur für Ton. |
| Ausgabe der Abschnitte (Erweitert) | **Einzelne Dateien** macht eine Datei pro Abschnitt, **Verbinden** fügt sie zusammen. |
| Art des Schnitts (Erweitert) | **Genau** schneidet am gewählten Bild. **Nur Keyframes** rechnet nichts neu, beginnt aber eventuell etwas früher. |
| Anfänge an Keyframes einrasten (Erweitert) | Bei Nur Keyframes: schiebt jeden Anfang dorthin, wo ein sauberer Schnitt möglich ist. |
| Spuren (Erweitert) | Welche Bild-, Ton- und Untertitelspuren bleiben. |
| ffmpeg-Befehl (Erweitert) | Zeigt den genauen Befehl, der ausgeführt wird. |

### Automatisch teilen (Erweitert)

| Einstellung | Bedeutung |
| --- | --- |
| Szenen | Teilt, wo das Bild plötzlich wechselt. Ein niedrigerer **Schwellwert** (anfangs 30 %) findet mehr Szenen. |
| Schwarz | Lässt schwarze Stellen weg, etwa um Werbung herum. **Schwarz ab** ist deren kürzeste Dauer. |
| Stille | Lässt stille Stellen weg. **Leiser als** (anfangs -35 dB) legt fest, was als Stille gilt; ein höherer Wert wie -25 findet mehr. |
| Gleich | Teilt die Datei in gleich lange Teile. |
| Abschnitt ab | Lässt kürzere Stücke weg. |

### Verbinden

| Einstellung | Bedeutung |
| --- | --- |
| Verlustfrei | Fügt Clips unverändert zusammen. Format, Größe und Ton müssen gleich sein. |
| Umwandeln | Gleicht alle Clips erst an. Das dauert länger und kostet etwas Qualität. |
| Größe, Bildrate | Für Umwandeln. Vom ersten Clip, wenn nichts anderes gewählt ist. Clips mit anderer Form bekommen schwarze Balken. |
| Qualität | Für Umwandeln: **Hoch**, **Ausgewogen** oder **Kleine Datei**. |

### Untertitel und Nach Text schneiden

| Einstellung | Bedeutung |
| --- | --- |
| Gesprochene Sprache | Automatisch oder von Hand, falls die falsche erkannt wird. |
| Sprachmodell (Erweitert) | **Klein** (190 MB), **Mittel** (540 MB) oder **Groß (Turbo)** (570 MB). Größere machen weniger Fehler und brauchen länger. |
| .srt-Datei, Spur im Video (Erweitert) | Eine Textdatei neben dem Video oder Untertitel darin, die sich ein- und ausschalten lassen. |
| Ins Englische übersetzen (Erweitert) | Schreibt die Untertitel auf Englisch. Mit Groß (Turbo) nicht möglich. |

### Untertitel bearbeiten

| Einstellung | Bedeutung |
| --- | --- |
| Beginn, Ende | Wann der Untertitel zu sehen ist. Die Pfeilknöpfe übernehmen die aktuelle Stelle im Video. Ein Nachbar, der sich überschneiden würde, macht Platz. |
| Teilen, Verbinden | Macht zwei Untertitel aus einem, an der angeklickten Stelle im Text, oder verbindet ihn mit dem nächsten. |
| Ersetzen (Erweitert) | Ersetzt ein Wort in allen Untertiteln, etwa einen falsch verstandenen Namen. Hinter dem Knopf über der Liste. |
| Alle verschieben (s) (Erweitert) | Zeigt alle Untertitel früher oder später. Hinter demselben Knopf. |
| Eigene Datei | Speichert eine `.srt`-Datei neben dem Video. Stammen die Untertitel aus einer `.srt`-Datei, wird diese aktualisiert; andere Dateien werden nie ersetzt. |
| Fest im Bild | Macht ein neues Video, `Name-captions`, in dem die Untertitel immer zu sehen sind. Das Bild wird neu berechnet, das dauert etwas; der Ton wird möglichst kopiert. |
| Spur (Erweitert) | Macht eine Kopie des Videos mit Untertiteln, die sich ein- und ausschalten lassen, ohne Neuberechnung. |
| S, M, L, Oben, Kasten (Erweitert) | Schriftgröße, Platz und Hintergrund für **Fest im Bild**. Die Vorschau zeigt das Ergebnis. |

### Das Fenster Einstellungen

| Einstellung | Bedeutung |
| --- | --- |
| Neue Versionen melden | Fragt GitHub einmal pro Start. Anfangs an. |
| Akzentfarbe | Die Farbe von Knöpfen und Marken. |
| Videowerkzeuge | Welches ffmpeg die Arbeit macht. Es ist in der App enthalten, hier muss nichts geändert werden. |
| Wellenform in der Zeitleiste anzeigen | Zeichnet den Ton unter die Abschnitte. Anfangs an. |
| Abschnitte beim erneuten Öffnen wiederherstellen | Bringt frühere Abschnitte und ungespeicherte Untertitel zurück. Anfangs an. **Gemerkte löschen** vergisst alle. |
| Wenn fertig (Erweitert) | Einen Ton abspielen, den Ordner öffnen oder den Computer in den Ruhezustand versetzen. Anfangs alles aus. |

### Tastatur

| Taste | Was sie tut |
| --- | --- |
| `Leertaste` | Abspielen oder anhalten |
| `I` / `O` | Anfang oder Ende setzen |
| `←` / `→` | Ein Bild zurück oder vor. Mit `Umschalt` zum nächsten Keyframe, mit `Alt` eine Sekunde. |
| `Pos1` / `Ende` | Zum Anfang oder Ende springen |
| `S` | Abschnitt teilen (Erweitert) |
| `Entf` | Abschnitt löschen (Erweitert) |
| `C` | Bild speichern |
| `Strg/⌘+E` | Exportieren oder verbinden |
| `Strg/⌘+Z` | Rückgängig, mit `Umschalt` wiederholen |
| `Strg/⌘+S` | Projekt speichern, im Bereich Untertitel die `.srt`-Datei |
| `I` / `O`, `↑` / `↓` | Im Bereich Untertitel: Beginn oder Ende setzen, zum vorigen oder nächsten gehen |
| `Strg/⌘+Eingabe` | Beim Schreiben eines Untertitels: zum nächsten gehen |

## Gut zu wissen

- **Keyframes** sind die Bilder, ab denen sich ein Video kopieren lässt. Genaue Schnitte gehen bei H.264 und HEVC in MP4, MOV, MKV und MPEG-TS, nicht bei Zeilensprung, HDR oder kaum vorhandenen Keyframes. Dann beginnt der Schnitt am Keyframe davor, und die App sagt warum.
- **Drehen** geht bei MP4 und MOV; für andere Dateien MP4 als Container wählen.
- **Spracherkennung** dauert und macht Fehler. Füllwörter wie „ähm“ fehlen oft, daher die Schnitte anhören. Das Sprachmodell (190 MB) wird nach Rückfrage einmal geladen.
- **Senden an:** Fertige Videos lassen sich an Shrink Smithy weitergeben, Tondateien an Audio Smithy, wenn diese installiert sind.
- **Sprache:** Die App folgt dem System; das Menü oben rechts ändert sie.

## Datenschutz

Videos verlassen den Computer nicht. Geladen wird nur nach Rückfrage: das Sprachmodell für Untertitel und ffmpeg,
falls keines gefunden wird. Einmal pro Start fragt die App GitHub nach einer neuen Version. Das lässt sich
abschalten, und nichts wird von selbst installiert.

## Lizenz

Copyright © 2026 JustSomeInu. Freie Software unter der [GNU General Public License](LICENSE), Version 3 oder neuer,
ohne jede Gewährleistung. Hinweise für Entwickler und zu enthaltenen Teilen anderer stehen in der [englischen Fassung](README.md).
