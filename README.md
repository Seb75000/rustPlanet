# rustPlanet

Clone Rust de [Xplanet](https://xplanet.sourceforge.net/) : rendu de la
Terre (et plus tard d'autres planètes) jour/nuit, avec nuages, relief
ombré et reflets spéculaires — par calcul pixel à pixel sur CPU, sans
moteur 3D.

```console
$ cargo run --release -- --map earth.jpg -o terre.png
Date UTC : 2026-12-08 10:12:33 — point subsolaire : lat -22.71°, lon -27.86°
Sortie : terre.png (1024x512)
```

## Sommaire

1. [Démarrage rapide](#démarrage-rapide)
2. [Galerie d'exemples](#galerie-dexemples)
3. [Les cartes](#les-cartes)
4. [Les trois projections](#les-trois-projections)
5. [Heure et ensoleillement](#heure-et-ensoleillement)
6. [Relief et reflets](#relief-et-reflets)
7. [Toutes les options](#toutes-les-options)
8. [Recettes prêtes à l'emploi](#recettes-prêtes-à-lemploi)
9. [Dépannage](#dépannage)
10. [Développement](#développement)

## Démarrage rapide

```console
$ cargo build --release
$ rustplanet --map maps/earth-color.jpg --night-map maps/earth-night.jpg \
             --cloud-map maps/clouds.png -o carte_du_monde.png
```

- Le programme affiche l'heure utilisée et le **point subsolaire**
  (l'endroit où le Soleil est au zénith) — pratique pour vérifier la
  cohérence d'un rendu.
- Sans `--date`, l'heure actuelle (UTC) est utilisée.
- Le format de sortie est déduit de l'extension : `.png`, `.jpg`,
  `.gif`, `.tiff`… (la transparence exige le PNG).
- **Compilez toujours en `--release`** : le rendu est ~20× plus rapide.

## Galerie d'exemples

Six vues d'un peu partout, sous des angles différents — toutes au
8 décembre 2026, les dates étant calées sur le point subsolaire pour
avoir la lumière voulue. Chaque commande est rejouable telle quelle
(avec les cartes de `maps/`, voir [Les cartes](#les-cartes)).

![Galerie rustPlanet](exemples/exemple_galerie.png)

### Himalaya au matin

Soleil bas au sud-est sur le plateau tibétain : le relief cuit dans
la carte jour (méthode xplanet) ressort en clair-obscur.

![Himalaya](exemples/exemple_himalaya.png)

```console
$ rustplanet --projection orthographic --latitude 28 --longitude 87 --radius 60 \
    --map maps/earth-color.jpg --night-map maps/earth-night.jpg --cloud-map maps/clouds.png \
    --bump-map maps/earth-bump.jpg --spec-map maps/Earth-specular.jpg \
    --starfreq 0.001 --date 20261208.045200 --width 1600 -o exemple_himalaya.png
```

### Blue Marble atlantique

Le disque complet à la façon des photos Apollo : Afrique, Atlantique,
 Antarctique ensoleillé, reflet spéculaire sur l'océan.

![Blue Marble](exemples/exemple_blue_marble.png)

```console
$ rustplanet --projection orthographic --latitude 8 --longitude=-15 --radius 45 \
    --map maps/earth-color.jpg --night-map maps/earth-night.jpg --cloud-map maps/clouds.png \
    --spec-map maps/Earth-specular.jpg \
    --starfreq 0.001 --date 20261208.111200 --width 1600 -o exemple_blue_marble.png
```

### Coucher du soleil sur le Japon

Projection `aimed` depuis le Pacifique : le terminateur du soir coupe
pile Honshu (subsolaire à 67,7°E, la ligne de coucher calculée pour
Tokyo), les lumières s'allument à l'est de la nuit qui avance.

![Japon au coucher](exemples/exemple_japon_coucher.png)

```console
$ rustplanet --projection aimed --latitude 36 --longitude 139 \
    --camera-latitude 24 --camera-longitude 152 --camera-altitude 2 --fov 50 \
    --map maps/earth-color.jpg --night-map maps/earth-night.jpg --cloud-map maps/clouds.png \
    --starfreq 0.001 --date 20261208.072100 --width 1600 -o exemple_japon_coucher.png
```

### Midi d'été en Australie

Solstice approchant : le Soleil est à 88° d'élévation, glint sur la
Grande Baie Australe.

![Australie](exemples/exemple_australie.png)

```console
$ rustplanet --projection orthographic --latitude=-26 --longitude 134 --radius 60 \
    --map maps/earth-color.jpg --night-map maps/earth-night.jpg --cloud-map maps/clouds.png \
    --spec-map maps/Earth-specular.jpg \
    --starfreq 0.001 --date 20261208.025600 --width 1600 -o exemple_australie.png
```

### Nuit polaire, vue du pôle

Vue zénithale depuis 3 rayons planétaires au-dessus du pôle Nord :
Arctique dans la nuit polaire de décembre, terminateur en arc,
étoiles denses (`--starfreq 0.003`).

![Pôle Nord](exemples/exemple_pole_arctique.png)

```console
$ rustplanet --projection aimed --latitude 90 --camera-altitude 3 --fov 80 \
    --map maps/earth-color.jpg --night-map maps/earth-night.jpg --cloud-map maps/clouds.png \
    --starfreq 0.003 --date 20261208.120000 --width 1600 -o exemple_pole_arctique.png
```

### Rocheuses en fin d'après-midi

Soleil bas au sud-ouest sur la chaîne frontale : le relief tranche
sur les Grandes Plaines.

![Rocheuses](exemples/exemple_rocheuses.png)

```console
$ rustplanet --projection orthographic --latitude 40 --longitude=-106 --radius 55 \
    --map maps/earth-color.jpg --night-map maps/earth-night.jpg --cloud-map maps/clouds.png \
    --bump-map maps/earth-bump.jpg \
    --starfreq 0.001 --date 20261208.201200 --width 1600 -o exemple_rocheuses.png
```

## Les cartes

Toutes les cartes sont des projections **équirectangulaires** : bord
gauche = −180°, bord droit = +180°, haut = pôle Nord — l'orientation
des cartes « Blue Marble » de la NASA. Le dossier `maps/` du dépôt
fournit l'ensemble utilisé par la galerie (jour, nuit, relief, nuages,
spéculaire — dérivés des originaux NASA, domaine public) : les
commandes du README sont rejouables telles quelles après un clone.

| Option | Rôle | Format attendu |
|---|---|---|
| `--map` *(requis)* | surface éclairée | couleurs, ex. Blue Marble |
| `--night-map` | face nuit : lumières des villes | Black Marble ; sans elle, la face nuit est la carte jour assombrie à 6 % |
| `--cloud-map` | couverture nuageuse | fichier **ou URL http/https**. PNG RGBA : **alpha = couverture** ; JPEG météo (niveaux de gris) : **luminance = couverture** (blanc = couvert). Blancs le jour, quasi noirs la nuit avec extinction renforcée des lumières des villes (50 % de couverture éteint 75 % des lumières) |
| `--bump-map` | relief pour l'ombrage | niveaux de gris, clair = haut ; mêmes dimensions que `--map` |
| `--spec-map` | masque des reflets (océans) | luminance **ou** alpha = intensité du reflet |

### Cartes géantes (TIFF NASA)

Les originaux (43 200×21 600 et plus, jusqu'à 535 Mo) ne tiennent pas
en mémoire : le convertisseur intégré travaille **en flux**, bande par
bande (~100 Mo de RAM quel que soit le fichier), par moyenne de surface :

```console
$ cargo run --release --example tiff2map -- Earth-Color.tif maps/earth-color.jpg 16384
```

Le dernier paramètre est la largeur de sortie — 8192 suffit pour des
vues larges, 16384 pour des zooms serrés (voir [Dépannage](#dépannage)
pour la mémoire).

Trois scripts de validation croisée (Python, via `uv run --with
tifffile --with imagecodecs --with numpy --with pillow`) vérifient la
conversion contre un décodeur LZW indépendant : `scripts/verify_conversion.py`
(points fixes), `scripts/grid_check.py` (grille aléatoire),
`scripts/edge_check.py` (coins et bords).

## Les trois projections

### `rectangular` — la carte complète (défaut)

Le monde entier à plat, avec terminateur jour/nuit. C'est la sortie
« fond de carte ».

```console
$ rustplanet --map maps/earth-color.jpg --night-map maps/earth-night.jpg \
             --cloud-map maps/clouds.png --geometry 2048x1024 -o carte_du_monde.png
```

### `orthographic` — le globe vu de l'infini

Le disque vu de très loin : centre réglé par `--latitude/--longitude`,
orientation par `--rotate` (antihoraire), taille par `--radius`
(% de la hauteur de sortie).

```console
$ rustplanet --projection orthographic --latitude 48.85 --longitude 2.35 \
    --radius 45 --background transparent \
    --map maps/earth-color.jpg --night-map maps/earth-night.jpg \
    --cloud-map maps/clouds.png --bump-map maps/earth-bump.jpg \
    --spec-map maps/Earth-specular.jpg -o globe_france.png
```

Astuce géométrique : en orthographique la caméra est à l'infini, la
« distance » n'existe pas — seul compte le rayon apparent.

### `aimed` — la caméra à position finie (modèle `-origin`/`-target` de xplanet)

Une vraie perspective : la caméra est quelque part (`--camera-latitude`,
`--camera-longitude`, `--camera-altitude` en rayons planétaires au-dessus
de la surface) et **vise un point** (`--latitude`/`--longitude`), qui
tombe exactement au centre du cadre. L'ouverture est réglée par `--fov`
(degrés, horizontal). Sans options caméra, elle se place à la verticale
du point visé.

```console
$ rustplanet --projection aimed --latitude 48.85 --longitude 2.35 \
    --camera-latitude 0 --camera-longitude=2.35 --camera-altitude 2.5 --fov 45 \
    --map maps/earth-color.jpg -o france_depuis_equateur.png
```

## Heure et ensoleillement

- `--date YYYYMMDD[.HHMMSS]` : date **UTC** au format xplanet
  (ex. `20261208.074500` = 8 déc. 2026, 7 h 45 UTC). Défaut : maintenant.
- La position du Soleil (formules de l'*Astronomical Almanac*, ~0,01°,
  vérifiée par croisement avec l'algorithme PSA) détermine tout
  l'éclairage.
- `--twilight DEG` (défaut 6) : demi-largeur du crépusculaire. 0 =
  transition franche au terminateur, 12 = fondu large.
- `--dawn F` (défaut 1 ; orthographique et aimed) : teinte de l'aube
  et du crépuscule par extinction atmosphérique — la lumière traverse
  d'autant plus d'air que le soleil est bas, et l'air absorbe le bleu :
  teinte dorée continue, de presque rien à midi au maximum au
  terminateur. 0 = sans teinte, 2-3 = soleil couchant de cinéma.
- La face nuit affiche la carte nocturne — contenu **émissif** : sans
  lumière directionnelle, le relief ne s'y applique pas (comme xplanet).

## Relief et reflets

Le relief suit la méthode xplanet (`Map::AddBumpMap`) : l'ombrage est
**cuit dans la carte jour** en une passe par texel, avant toute
projection. Concrètement :

- `--bump-map` + `--bump-scale` (défaut 1, l'échelle xplanet) : la
  surface est déplacée par la hauteur, la normale 3D exacte vient du
  produit vectoriel des différences finies vers les voisins, et
  l'ombrage est le **ratio** de l'éclairement du relief sur celui de la
  sphère lisse — l'angle d'incidence est divisé, le contraste reste
  doux de midi au terminateur. Les pentes sombres fondent vers le texel
  **nuit** de la même position, jamais vers du noir pur.
- La carte de relief doit avoir **les mêmes dimensions** que la carte
  jour (les cartes 16384x8192 fournies vont ensemble).
- Conséquences du précalcul : le relief vaut pour **toutes les
  projections** (y compris rectangulaire), il traverse le terminateur
  avec le même fondu jour/nuit que le reste de la carte, et il reste
  lisse à tout niveau de zoom. Les pôles ne sont pas ombrés (comme
  xplanet).
- `--spec-map` + `--spec-strength` (1) + `--spec-power` (64) : reflet
  Blinn-Phong du Soleil, masqué par la carte (océans). Le reflet
  n'apparaît que là où le soleil est réellement levé.

## Toutes les options

### Général

| Option | Défaut | Description |
|---|---|---|
| `--map FILE` | — | carte jour équirectangulaire *(requis)* |
| `--night-map FILE` | — | carte nuit (lumières des villes) |
| `--cloud-map FILE\|URL` | — | carte de nuages : PNG RGBA (alpha = couverture) ou URL http/https (JPEG météo : blanc = couvert) ; téléchargement borné à 60 s / 256 Mo |
| `-o, --output FILE` | — | image de sortie ; format déduit de l'extension |
| `--date YYYYMMDD[.HHMMSS]` | maintenant | date UTC au format xplanet |
| `--geometry WxH` | `1024x512` | dimensions de sortie (syntaxe xplanet) |
| `--width PX` | — | largeur de sortie ; seule, elle déduit la hauteur |
| `--height PX` | — | hauteur de sortie ; seule, elle déduit la largeur |
| `--twilight DEG` | `6` | demi-largeur du crépusculaire ; 0 = franche |

Dimensions de sortie : `--width`/`--height` priment sur `--geometry`.
Une seule dimension donnée déduit l'autre en conservant le ratio — celui
de `--geometry` s'il est fourni, sinon le ratio naturel de la projection
(2:1 en rectangulaire, carré en globe). Les deux ensemble fixent la
taille exacte :

```text
--width 2048                 → 2048x1024   (rectangulaire)
--width 1600                 → 1600x1600   (orthographique / aimed)
--geometry 1600x1200 --width 1920 → 1920x1440 (ratio 4:3 conservé)
--width 1920 --height 1200  → 1920x1200   (exact)
```

### Projection `orthographic`

| Option | Défaut | Description |
|---|---|---|
| `--latitude DEG` | `0` | latitude du centre du disque |
| `--longitude DEG` | `0` | longitude du centre du disque |
| `--rotate DEG` | `0` | rotation de la vue, antihoraire |
| `--radius PCT` | `45` | rayon du globe, en % de la hauteur |
| `--background black\|transparent` | `black` | fond derrière le globe |
| `--starfreq F` | `0` | densité d'étoiles du fond (fraction de pixels) |
| `--dawn F` | `1` | teinte de l'aube/crépuscule (extinction atmosphérique ; 0 = sans) |

### Projection `aimed`

| Option | Défaut | Description |
|---|---|---|
| `--latitude/--longitude DEG` | `0` | point **visé** (centre du cadre) |
| `--camera-latitude DEG` | cible | latitude de la caméra |
| `--camera-longitude DEG` | cible | longitude de la caméra |
| `--camera-altitude R` | `2.5` | altitude en rayons planétaires au-dessus de la surface |
| `--fov DEG` | `45` | champ de vision horizontal |
| `--background black\|transparent` | `black` | fond derrière le globe |
| `--starfreq F` | `0` | densité d'étoiles du fond (fraction de pixels) |
| `--dawn F` | `1` | teinte de l'aube/crépuscule (extinction atmosphérique ; 0 = sans) |

### Relief et reflets (toutes projections)

| Option | Défaut | Description |
|---|---|---|
| `--bump-map FILE` | — | carte de relief (gris : clair = haut), mêmes dimensions que `--map` |
| `--bump-scale F` | `1` | amplitude du relief (échelle xplanet ; 0 = aucun) |
| `--spec-map FILE` | — | masque de spéculaire (luminance ou alpha = reflet) |
| `--spec-strength F` | `1` | intensité du reflet |
| `--spec-power F` | `64` | concentration du reflet (plus grand = plus serré) |

## Étoiles

`--starfreq F` (défaut 0 ; projections orthographique et aimed) : la
méthode xplanet — F × aire pixels deviennent des étoiles, position
uniforme, éclat gris uniforme, un pixel chacune. Le réglage par défaut
de xplanet est 0,001 (une étoile pour mille pixels). Le ciel est
déterministe (graine fixe, comme `random()` non ensemencé dans
xplanet) : mêmes étoiles à chaque rendu. Sur fond transparent, les
étoiles sont opaques — elles restent visibles dans le PNG.

## Recettes prêtes à l'emploi

Carte du monde en ce moment, avec nuages :

```console
$ rustplanet --map maps/earth-color.jpg --night-map maps/earth-night.jpg \
    --cloud-map maps/clouds.png --geometry 2048x1024 -o maintenant.png
```

**Nuages quasi temps réel** : `--cloud-map` accepte une URL http/https.
Exemple avec une carte de couverture nuageuse mondiale actualisée
régulièrement — deux formats : le PNG 8192x4096 à canal alpha (le plus
fin, alpha = couverture) ou le JPEG 2048x1024 en niveaux de gris
(luminance = couverture) :

```console
$ rustplanet --map maps/earth-color.jpg --night-map maps/earth-night.jpg \
    --cloud-map https://clouds.matteason.co.uk/images/8192x4096/clouds-alpha.png \
    --geometry 2048x1024 -o maintenant.png
```

Globe centré sur la France, relief discret, à midi UTC en décembre :

```console
$ rustplanet --projection orthographic --latitude 48.85 --longitude 2.35 \
    --map maps/earth-color.jpg --night-map maps/earth-night.jpg \
    --cloud-map maps/clouds.png --bump-map maps/earth-bump.jpg \
    --date 20261207.120000 -o france_globe.png
```

La France visée depuis l'équateur (caméra à 2,5 rayons, lon 2,35°E) :

```console
$ rustplanet --projection aimed --latitude 48.85 --longitude 2.35 \
    --camera-latitude 0 --camera-longitude=2.35 --camera-altitude 2.5 \
    --map maps/earth-color.jpg -o france_depuis_equateur.png
```

L'aube sur l'Atlantique (8 déc. 2026, 7 h 45 UTC — Paris se lève à
7 h 36 UTC ce jour-là) :

```console
$ rustplanet --projection aimed --latitude 48.85 --longitude 2.35 \
    --camera-latitude 20 --camera-longitude=-40 --camera-altitude 2.5 --fov 45 \
    --map maps/earth-color.jpg --night-map maps/earth-night.jpg \
    --cloud-map maps/clouds.png --bump-map maps/earth-bump.jpg \
    --date 20261208.074500 -o france_aube.png
```

Zoom serré sur les Alpes au lever du jour :

```console
$ rustplanet --projection aimed --latitude 45.83 --longitude 6.86 \
    --camera-latitude 44.2 --camera-longitude=4.2 --camera-altitude 0.9 --fov 15 \
    --map maps/earth-color.jpg --night-map maps/earth-night.jpg \
    --cloud-map maps/clouds.png --bump-map maps/earth-bump.jpg \
    --date 20261208.074500 -o alpes.png
```

Globe sur fond transparent (pour incruster dans un montage) :

```console
$ rustplanet --projection orthographic --latitude 45.83 --longitude 6.86 \
    --background transparent --map maps/earth-color.jpg -o globe_alpha.png
```

## Dépannage

- **Longitude négative** : utilisez la syntaxe `--camera-longitude=-40`
  (signe `=`), sinon `-40` est interprété comme une option.
- **Mémoire** : les cartes 16384 chargent ~1,7 Go en rendu (jour + nuit +
  relief). Sur une machine modeste, convertissez plutôt en 8192
  (~550 Mo avec les nuages) — la différence n'est visible que sur des
  vues très serrées.
- **Rendu lent** : vérifiez que le binaire est compilé en `--release`.
- **Villes invisibles la nuit** : les nuages étouffent les lumières —
  c'est voulu (extinction renforcée : 50 % de couverture éteint 75 %
  des lumières). Retirez `--cloud-map` pour voir la carte nuit nue.
- **Sortie** : le format est déduit de l'extension de `-o` ; pour la
  transparence (`--background transparent`), utilisez `.png` (le JPEG
  ne porte pas d'alpha : le fond transparent y devient noir).

## Développement

```console
$ cargo test        # 48 tests : maths solaires (croisées avec PSA),
                   # rendu, projections, relief, spéculaire, dimensions,
                   # bout en bout (dont sortie JPEG)
$ cargo build --release
```

Structure : `src/sun.rs` (position du Soleil), `src/render.rs`
(projection rectangulaire, facteurs jour/nuit), `src/sampling.rs`
(échantillonnage bilinéaire), `src/bump.rs` (cuisson du relief dans la
carte jour, méthode xplanet), `src/stars.rs` (champ d'étoiles,
méthode xplanet), `src/ortho.rs` (projections
orthographique et visée, spéculaire), `examples/tiff2map.rs`
(conversion TIFF géants en flux), `scripts/` (validations croisées
Python).

Philosophie : chaque calcul critique est vérifié par croisement avec
une implémentation indépendante (algorithme solaire PSA, décodeur LZW
tifffile) — voir l'historique des commits pour des exemples où ces
vérifications ont attrapé des bugs réels.

## Origine et licence

Projet inspiré de [Xplanet](https://xplanet.sourceforge.net/) de Hari
Nayar : mêmes concepts, même esprit d'options, code neuf en Rust
s'appuyant sur l'écosystème de crates. Licence GPL-2.0 (voir `LICENSE`).

Développé par **Seb75000** et **Mistral.ai** — co-développement avec
l'agent de programmation [Mistral Vibe](https://mistral.ai), qui a
porté les algorithmes de xplanet, écrit le code Rust et ses tests,
et documenté le projet.
