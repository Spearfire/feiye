# Puts what release.yml built into the one release there is.
set -euo pipefail

version=$(node -p "require('./apps/desktop/package.json').version")
built="target/release/bundle/nsis/Feiye_${version}_x64-setup.exe"
test -s "$built.sig"
# Not called .exe, so that the installer is the only thing to click on.
app="feiye-$version.update"
cp "$built" "target/$app"
export VERSION="$version" APP="$app" SIGNATURE="$built.sig"

# What the app and the universal installer read to find the newest version.
node > target/latest.json <<'END'
const { VERSION, APP, SIGNATURE, NOTES, GITHUB_REPOSITORY } = process.env
const file = {
  signature: require("fs").readFileSync(SIGNATURE, "utf8").trim(),
  url: `https://github.com/${GITHUB_REPOSITORY}/releases/download/installer/${APP}`,
}
const platforms = { "windows-x86_64": file, "windows-x86_64-nsis": file }
console.log(JSON.stringify({ version: VERSION, notes: NOTES ?? "", pub_date: new Date().toISOString(), platforms }, null, 2))
END

old=""
if gh release view installer > /dev/null 2>&1; then
  old=$(gh release view installer --json assets --jq '.assets[].name' | tr -d '\r')
  out=$(gh release download installer --pattern latest.json --output - 2> /dev/null || true)
  if grep -qF "\"version\": \"$version\"" <<< "$out"; then
    echo "::error::Version $version is out already. Raise it in apps/desktop/package.json first."
    exit 1
  fi
else
  gh release create installer --draft --target "$GITHUB_SHA" --title "Universal Installer"
fi

# The files first, so that nothing ever points at one that is not there.
gh release upload installer "target/$app" target/x86_64-pc-windows-msvc/release/feiye_setup_x64.exe --clobber
gh release upload installer target/latest.json --clobber
gh release edit installer --draft=false --latest \
  --notes "Download **feiye_setup_x64.exe**. It always installs the newest version of Feiye. The other files are used by the installer and by updates in the app."
# So that the source code on its page is this version's.
gh api --silent --method PATCH "repos/$GITHUB_REPOSITORY/git/refs/tags/installer" -f sha="$GITHUB_SHA" -F force=true ||
  echo "::warning::The source code on the release page is still the one before"

# Versions nobody is offered any more.
for name in $old; do
  case "$name" in
    "$app") ;;
    feiye-*.update | Feiye_*_x64-setup.exe) gh release delete-asset installer "$name" --yes ;;
  esac
done
