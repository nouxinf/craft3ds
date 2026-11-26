# Agent rules

## Commit and push every change

Every change to this repository must be committed and pushed immediately after it
is made and verified — one logical change per commit.

1. Build and test first (`bash ./x.sh test`, `bash ./x.sh release`, or
   `bash ./x.sh build` depending on what changed). Never commit a broken tree.
2. Stage only the files that belong to the change.
3. Commit with a message that says *why* the change was made, not just what
   changed.
4. Push to `origin main` in the same step. Do not leave unpushed commits
   behind, and never force-push.

```sh
git add <files>
git commit -m "$(cat <<'EOF'
<why the change was made>

🤖 Generated with Codebuff
Co-Authored-By: Codebuff <noreply@codebuff.com>
EOF
)"
git push origin main
```

## Build and verification commands

- `bash ./x.sh build` — debug `.3dsx`
- `bash ./x.sh release` — release `.3dsx`
- `bash ./x.sh test` — host tests for `craft_core`
- `bash ./x.sh emu` — launch Azahar with a hidden window (never on the user's
  desktop); the game dumps its own screenshots and diagnostics to
  `%APPDATA%/Azahar/sdmc/3ds/craft3ds`

## Target

Minecraft Beta 1.8 on the **original 3DS/2DS**, not just the New 3DS: stay
inside the 64 MB application memory budget.
