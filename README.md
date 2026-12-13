# hbmenu-theme-db

Community themes for [hbmenu-plus](https://github.com/KaliLugu/hbmenu-plus), the Nintendo 3DS
homebrew launcher.

**[Create a theme](https://github.com/KaliLugu/hbmenu-theme-db/issues/new?template=1-create-theme.yml)** ·
**[Upload a .zip](https://github.com/KaliLugu/hbmenu-theme-db/issues/new?template=2-upload-zip.yml)**

To install a theme, extract its zip in `sdmc:/config/3ds-hbmenu/themes/`, then pick it in the
launcher's settings.

## Themes

<!-- catalog:start -->
<table>
<tr>
<td align="center" valign="top" width="33%"><img src="previews/minimal.png" width="240" alt="minimal"><br><b>Minimal</b><br>Sombre et sobre, sans effets ni images<br><sub><code>minimal</code> v1 · by <a href="https://github.com/KaliLugu">KaliLugu</a> · dark · minimal · db-only</sub><br><a href="https://github.com/KaliLugu/hbmenu-theme-db/raw/HEAD/zips/minimal.zip">Download</a> · <a href="https://github.com/KaliLugu/hbmenu-theme-db/issues/new?template=3-report-theme.yml&amp;theme-id=minimal">report</a></td>
<td align="center" valign="top" width="33%"><img src="previews/nuit.png" width="240" alt="nuit"><br><b>Nuit étoilée</b><br>Ciel nocturne, lune et lucioles<br><sub><code>nuit</code> v1 · by <a href="https://github.com/KaliLugu">KaliLugu</a> · dark · nature · db-only</sub><br><a href="https://github.com/KaliLugu/hbmenu-theme-db/raw/HEAD/zips/nuit.zip">Download</a> · <a href="https://github.com/KaliLugu/hbmenu-theme-db/issues/new?template=3-report-theme.yml&amp;theme-id=nuit">report</a></td>
<td align="center" valign="top" width="33%"><img src="previews/ocean.png" width="240" alt="ocean"><br><b>Océan</b><br>Sous la surface : rayons de lumière, sable et algues<br><sub><code>ocean</code> v1 · by <a href="https://github.com/KaliLugu">KaliLugu</a> · colorful · nature · db-only</sub><br><a href="https://github.com/KaliLugu/hbmenu-theme-db/raw/HEAD/zips/ocean.zip">Download</a> · <a href="https://github.com/KaliLugu/hbmenu-theme-db/issues/new?template=3-report-theme.yml&amp;theme-id=ocean">report</a></td>
</tr>
<tr>
<td align="center" valign="top" width="33%"><img src="previews/pikachu-gameboy-heme.png" width="240" alt="pikachu-gameboy-heme"><br><b>pikachu GB</b><br>Theme of the famous pikachu from the Game Boy on the hb-menu plus(by KaliLugu)<br><sub><code>pikachu-gameboy-heme</code> v1 · by <a href="https://github.com/xchackingg8192">xchackingg8192</a> · retro · db-only</sub><br><a href="https://github.com/KaliLugu/hbmenu-theme-db/raw/HEAD/zips/pikachu-gameboy-heme.zip">Download</a> · <a href="https://github.com/KaliLugu/hbmenu-theme-db/issues/2">issue</a> · <a href="https://github.com/KaliLugu/hbmenu-theme-db/issues/new?template=3-report-theme.yml&amp;theme-id=pikachu-gameboy-heme">report</a></td>
<td align="center" valign="top" width="33%"><img src="previews/retro.png" width="240" alt="retro"><br><b>Rétro GB</b><br>Quatre nuances de vert, façon console portable 1989<br><sub><code>retro</code> v1 · by <a href="https://github.com/KaliLugu">KaliLugu</a> · retro · pixel-art · game · db-only</sub><br><a href="https://github.com/KaliLugu/hbmenu-theme-db/raw/HEAD/zips/retro.zip">Download</a> · <a href="https://github.com/KaliLugu/hbmenu-theme-db/issues/new?template=3-report-theme.yml&amp;theme-id=retro">report</a></td>
<td align="center" valign="top" width="33%"><img src="previews/sakura.png" width="240" alt="sakura"><br><b>Sakura</b><br>Cerisiers en fleurs, pétales en guise de bulles<br><sub><code>sakura</code> v1 · by <a href="https://github.com/KaliLugu">KaliLugu</a> · light · nature · db-only</sub><br><a href="https://github.com/KaliLugu/hbmenu-theme-db/raw/HEAD/zips/sakura.zip">Download</a> · <a href="https://github.com/KaliLugu/hbmenu-theme-db/issues/new?template=3-report-theme.yml&amp;theme-id=sakura">report</a></td>
</tr>
</table>
<!-- catalog:end -->

Texts are drawn as bars in the previews.

## Publish a theme

Everything happens in an issue: choose your colors and drop your images in the form, or upload a
`.zip` if you already have a `theme.cfg`. The theme is checked automatically and published within
a few minutes. If something is wrong, the bot says what: edit the issue and it tries again.

- Tick **Preview only** to see the result first, then untick it in the issue to publish.
- To update a theme, open a new issue with the same theme ID, from the same GitHub account.
- PNG images only, resized if needed. A zip contains `theme.cfg` and its images, nothing else.
- GitHub account at least 30 days old, 3 new themes and 10 submissions per day.

Format of `theme.cfg`: [hbmenu-plus/themes](https://github.com/KaliLugu/hbmenu-plus/tree/master/themes).

## Use the database

`https://raw.githubusercontent.com/KaliLugu/hbmenu-theme-db/main/index.json` lists every theme.
Paths are relative to that file. Each theme is available as a `zip`, or file by file (`path` +
`files[].name`). `version` increases with each update. GitHub caches these files for a few
minutes: check the `sha256`, and try again later if it differs.

## How it works

`themes/` and `moderation.json` are the source. The bot generates `index.json`, `zips/`,
`previews/`, `thumbs/` and the gallery above: don't edit them.

Nothing received is published as is: `theme.cfg` is rewritten from the known settings and images
are re-encoded from their pixels. This proves that a submission is a theme, **not that its
content is acceptable**: that part relies on reports and on the labels below.

## Moderation

| Action | How |
|---|---|
| Take a theme down | Label `remove` on the issue that published it (linked from the gallery) |
| Also block its author | Label `ban` instead (their other themes stay online) |
| Review themes before publication | Repository variable `AUTO_PUBLISH` = `false`: the bot opens pull requests |
| Undo a removal or a ban | Edit `moderation.json` |

The issue itself still shows the images: delete it if they are a problem. A removed theme also
stays in the git history and on the consoles that installed it. The themes bundled at the start
have no issue: delete their folder in `themes/` by hand.

The `drafts` branch holds the previews of unpublished themes. It can be deleted at any time.

## Setup

Push to `main`: the `Catalog` workflow creates the labels, and the forms are ready. The bot pushes
to `main`, so a branch protection rule must let it through. Only for review mode: Settings →
Actions → General → **Allow GitHub Actions to create and approve pull requests**.

## Development

```sh
cargo test --manifest-path tool/Cargo.toml
cargo run --manifest-path tool/Cargo.toml -- check      # every stored theme
cargo run --manifest-path tool/Cargo.toml -- generate   # index, zips, previews, gallery
```

New color or effect in hbmenu-plus: add it to `tool/src/theme.rs` and to the issue form.
