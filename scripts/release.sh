#!/usr/bin/env bash
# Local release: builds Flask-<version>.dmg and, when the extension changed since the previous
# release, flask-bridge-<ext version>.vsix; creates the annotated tag v<version>, pushes it and
# publishes a GitHub release with the built files (gh); then commits and pushes to main the README's
# download links pointing at that release.
# <version> comes from apps/flask/Cargo.toml; <ext version> from the extension's package.json.
# Signing/notarization follow build-dmg.sh (FLASK_SIGN_IDENTITY, FLASK_NOTARY_PROFILE).
set -euo pipefail
cd "$(dirname "$0")/.."

die() { echo "release: $*" >&2; exit 1; }

ext=extensions/vscode-flask-bridge
version=$(cd apps/flask && cargo pkgid | sed 's/.*[#@]//')
ext_version=$(node -p "require('./$ext/package.json').version")
tag=v$version

[[ -z "$(git status --porcelain)" ]] || die "há mudanças não commitadas"
[[ "$(git branch --show-current)" == main ]] || die "a release sai da main"
git fetch --quiet --tags origin main
[[ "$(git rev-parse HEAD)" == "$(git rev-parse origin/main)" ]] || die "a main local difere de origin/main"
if git rev-parse -q --verify "refs/tags/$tag" >/dev/null; then die "a tag $tag já existe"; fi
gh auth status >/dev/null 2>&1 || die "gh não está autenticado (rode gh auth login)"
[[ -n "${FLASK_SIGN_IDENTITY:-}" ]] || echo "release: aviso: FLASK_SIGN_IDENTITY vazio, o .dmg sai sem assinatura (ADR-0005)" >&2

# The extension ships only when what goes into the .vsix (src, package.json, tsconfig) changed since
# the previous release; a changed extension needs a new version so two .vsix never share one.
prev=$(git describe --tags --abbrev=0 --match 'v*' 2>/dev/null || true)
with_ext=
if [[ -z "$prev" ]] || ! git diff --quiet "$prev" HEAD -- "$ext/src" "$ext/package.json" "$ext/tsconfig.json"; then
  if [[ -n "$prev" ]]; then
    prev_ext_version=$(git show "$prev:$ext/package.json" | node -p 'JSON.parse(require("fs").readFileSync(0)).version')
    [[ "$prev_ext_version" != "$ext_version" ]] || die "a extensão mudou desde $prev; suba a versão em $ext/package.json"
  fi
  with_ext=1
  echo "release: inclui a extensão $ext_version"
else
  echo "release: extensão sem mudanças desde $prev, o .vsix fica de fora"
fi

make dmg ${with_ext:+package-ext}
# The tag must name exactly the source that was built (a version bump can rewrite Cargo.lock).
[[ -z "$(git status --porcelain)" ]] || die "a build alterou arquivos versionados; commite e rode de novo"

dist=apps/flask/target/dist
assets=("$dist/Flask-$version.dmg")
if [[ -n "$with_ext" ]]; then
  assets+=("$dist/flask-bridge-$ext_version.vsix")
  cp target/ext-stage/flask-bridge.vsix "${assets[1]}"
fi

git tag -a "$tag" -m "Flask $version"
git push origin "$tag" || { git tag -d "$tag" >/dev/null; die "falha ao enviar a tag $tag"; }
gh release create "$tag" "${assets[@]}" --verify-tag --title "Flask $version" --generate-notes ||
  die "tag $tag enviada, mas a release falhou; refaça com: gh release create $tag ${assets[*]} --verify-tag --title 'Flask $version' --generate-notes"

# Only now that the release exists, point the README's download links at it. The .vsix link keeps
# naming the last release that shipped one.
links=(-e "s|\[Flask-[^]]*\.dmg\]\(\.\./\.\./releases/download/[^)]*\)|[Flask-$version.dmg](../../releases/download/$tag/Flask-$version.dmg)|")
if [[ -n "$with_ext" ]]; then
  links+=(-e "s|\[flask-bridge-[^]]*\.vsix\]\(\.\./\.\./releases/download/[^)]*\)|[flask-bridge-$ext_version.vsix](../../releases/download/$tag/flask-bridge-$ext_version.vsix)|")
fi
sed -E "${links[@]}" README.md >README.md.tmp && mv README.md.tmp README.md
if git diff --quiet -- README.md; then
  echo "release: aviso: nenhum link de download encontrado no README.md" >&2
else
  git commit --quiet -m "docs(readme): aponta os downloads para a release $tag" -- README.md
  git push --quiet origin main || die "release publicada, mas o push do README falhou; rode: git push origin main"
fi
