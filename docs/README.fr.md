<h1 align="center">Macronaut : auto clicker gratuit et enregistreur de macros pour Windows</h1>

<p align="center"><a href="../README.md">English</a> · <b>Français</b> · <a href="README.de.md">Deutsch</a> · <a href="README.es.md">Español</a></p>

<p align="center"><b>Un auto clicker open source qui réagit à l'écran.</b><br>
Enregistrez vos clics et vos frappes, ou dessinez un script : attendre qu'un
élément apparaisse, cliquer là où il se trouve vraiment, et continuer s'il
n'apparaît pas. Dans n'importe quelle application Windows, sans écrire de code.</p>

<h3 align="center">
  <a href="https://github.com/gtjevptje/Macronaut/releases/latest/download/Macronaut.exe">⬇&nbsp;&nbsp;Télécharger Macronaut pour Windows</a>
  <br><sub>Au premier lancement, Windows affiche <b>« Windows a protégé votre ordinateur »</b> :
  cliquez sur <b>Informations complémentaires → Exécuter quand même</b>.
  Windows fait cela pour toute application non signée.</sub>
</h3>

<p align="center"><i>Un seul fichier de 17 Mo, écrit en Rust. Pas d'installation nécessaire,
pas de compte, rien d'autre à installer. Il se met à jour tout seul.</i></p>

<p align="center"><img alt="Un script Macronaut en cours d'exécution sur le canevas, avec le journal ouvert" src="hero.png" width="100%"></p>

> **L'application elle-même est en anglais.** Cette page est un résumé traduit ;
> le [README anglais complet](../README.md) fait référence.

## Ce qu'il fait

- **Un auto clicker simple.** Ouvrez le panneau Auto-clicker en bas à gauche :
  intervalle, bouton de la souris, nombre de répétitions, position. Appuyez sur
  Start ou F8, c'est tout.
- **Des scripts d'exemple déjà prêts.** Un auto clicker, un script qui garde
  votre PC éveillé par de petits mouvements de souris, et Star Macronaut, une
  courte démo qui trouve son chemin sur une page web en lisant l'écran.
- **Un enregistreur de macros.** Enregistrez vos clics, vos touches, le
  défilement et les glisser-déposer : tout arrive sous forme d'étapes que vous
  pouvez modifier, les pauses comme étapes Wait.
- **Il réagit à l'écran.** Attendez une image, un texte (lu par l'OCR de
  Windows) ou la couleur d'un pixel, puis cliquez là où l'élément a été trouvé,
  pas à une coordonnée qui était juste hier.
- **Il décide.** Chaque détection a une branche « trouvé » et une branche « pas
  trouvé », avec des boucles, des variables et des sauts.
- **Clavier et souris dans le même script.** Maintenez une touche enfoncée
  pendant que la souris clique ; tout est relâché à la fin.
- **Il atteint les programmes qui ignorent les entrées ordinaires.** Plusieurs
  modes d'envoi au choix, dont un pilote noyau que les jeux voient comme un
  vrai clavier.
- **Raccourci global** pour démarrer et arrêter, et des scripts différents sur
  des touches différentes.

## Gratuit, entièrement

Pas de version d'essai, pas de filigrane, pas de compte, pas de publicité et
aucune limite sur ce qu'un script peut faire.

## Questions fréquentes

### Est-ce vraiment gratuit ?

Oui, tout. Rien n'expire et rien ne vous relance.

### Pourquoi Rust ?

Un outil qui envoie des frappes à votre place doit être petit, rapide et facile
à vérifier. La version 2.3 était du Python emballé dans un fichier de 78 Mo ; la
2.5 est la même application réécrite de zéro en Rust, dans un seul fichier de
17 Mo. Vos scripts et réglages sont conservés : ils sont convertis une fois au
premier lancement, et les originaux sont gardés dans un dossier de sauvegarde.

### Pourquoi Windows dit-il que ce n'est pas sûr ?

Parce que le fichier n'est pas encore signé. SmartScreen avertit pour tout
nouvel exécutable qu'il ne connaît pas. Vous n'avez pas à me croire sur parole :
tout le code source est dans ce dépôt.

### Est-ce que ça marche dans un jeu ?

Souvent, oui. Mais lisez d'abord l'avertissement ci-dessous.

### Est-ce open source ?

Oui, entièrement, sous licence GNU GPL v3. Vous pouvez lire le code, le
modifier et le compiler vous-même avec `cargo`.

## Vie privée

Pas de compte. Les scripts tournent uniquement sur votre PC. Ce qui peut en
sortir : la recherche de mises à jour ; un comptage anonyme des copies utilisées
chaque jour et chaque semaine (un petit téléchargement, sans identifiant,
désactivable dans Settings › Privacy) ; et les rapports de plantage, seulement
si vous les acceptez. Détails dans la
[politique de confidentialité](https://gtjevptje.github.io/Macronaut/privacy.html) (en anglais).

## Avertissement

Macronaut envoie de vraies entrées clavier et souris. **Beaucoup de jeux et de
services en ligne interdisent l'automatisation dans leurs conditions
d'utilisation, et vous pouvez y perdre votre compte.** Lisez leurs règles avant.
Aucune garantie d'aucune sorte ; voir la [licence](../LICENSE).

## Un problème, une idée ?

[Ouvrez un ticket](https://github.com/gtjevptje/Macronaut/issues/new/choose)
(de préférence en anglais). C'est le projet d'une seule personne.

<p align="center"><sub>Si Macronaut vous est utile, une ⭐ sur ce dépôt aide
d'autres personnes à le trouver.</sub></p>

<p align="center">
  <a href="https://github.com/gtjevptje/Macronaut/releases/latest/download/Macronaut.exe"><b>⬇&nbsp;&nbsp;Télécharger Macronaut pour Windows</b></a>
  &nbsp;·&nbsp; <a href="https://gtjevptje.github.io/Macronaut/">Site web</a>
  &nbsp;·&nbsp; <a href="../README.md">README complet (anglais)</a>
</p>
