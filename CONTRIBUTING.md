# Contributing

AI coding agents: read [`AGENTS.md`](AGENTS.md) first.

## Translating the menu

The menu's text can be shown in any language, and the translations come from players. Each
language is one file in [`translations/`](translations). Every release is built with all the files
that are there, so once your pull request is merged, your language is in the next release, picked
under **Menu > Language**.

### Add a language

1. Copy [`translations/en.toml`](translations/en.toml) to a new file named after the language's code:
   `zh-CN.toml` (Simplified Chinese), `zh-TW.toml`, `ja.toml`, `ko.toml`, `de.toml`, `fr.toml`,
   `es.toml`, `pt-BR.toml`, `ru.toml`, `tr.toml`, ...
2. At the top, set `language` to the language's own name, as its speakers write it:
   `language = "简体中文"`, `language = "Deutsch"`.
3. For Chinese, Japanese, Korean and other scripts Segoe UI doesn't cover, add a font that Windows
   has: `font = "Microsoft YaHei UI"` (Simplified Chinese), `"Microsoft JhengHei UI"` (Traditional
   Chinese), `"Yu Gothic UI"` (Japanese), `"Malgun Gothic"` (Korean). Latin, Cyrillic and Greek
   need nothing.
4. Under `[strings]`, translate the **right-hand side** of each line. Never change the left-hand
   side: it's how the mod finds the text.

   ```toml
   "Invincible (god mode)" = "无敌（上帝模式）"
   "Weather" = "天气"
   ```

5. Open a pull request with just your file.

Translate every line. The tests (`cargo test`, also run on every pull request) check that each
language has every line of `en.toml` and list any that are missing. Not sure about a line? Ask in
the pull request.

**Translate the meaning, not the words.** Think about what the line does in the menu, then write
what a player of your language would call it: the word your language's games and car magazines
use, not a word-for-word copy. The same English word can need two different words: "Muscle" is a
body slider, "Muscle cars" a vehicle group.

### Keep in mind

- **Keep it short.** The menu is narrow; a label much longer than the English gets cut with "...".
- **Keep the keys and numbers as they are:** `F8`, `Enter`, `Left / Right`, `WASD`, `Shift`, `Ctrl`,
  `m`, `km/h`, `$20,000`.
- **Names stay as they are.** Characters, vehicles, people, places and the game's own terms come from
  the game and are not in the file. Where an English line mentions a character, keep the name.
- **Rows ending in `: Left / Right`** are sliders: the player changes them with the arrow keys.
- The file must stay valid TOML: text in `"double quotes"`, and a `"` inside the text written as `\"`.
  Most editors check this for you; the release build stops with the file name and the line if not.

### Update a language

When the mod gets new or changed text, `en.toml` changes with it, and the same change adds the
new lines to **every** language file (so no language falls behind). Native speakers are welcome to
improve those lines: compare with `en.toml` (any diff tool, or the pull request that changed it)
and fix them. Lines whose English
changed or went away are simply not used anymore; they do no harm, but you can delete them.

### Rules

- Your own work only: never paste text taken from the game's files.
- By opening the pull request you agree that your translation is shipped with worldsmith.
