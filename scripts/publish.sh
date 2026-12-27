# Puts what release.yml built where people and the app find it. The universal installer is the only thing
# on the releases page. The version that it and the app's own updates fetch lies in the branch "updates",
# which holds nothing else and starts afresh each time, so that the repository does not grow.
set -euo pipefail

version=$(node -p "require('./apps/desktop/package.json').version")
built="target/release/bundle/nsis/Feiye_${version}_x64-setup.exe"
test -s "$built.sig"

names=""
if gh release view installer > /dev/null 2>&1; then
  names=$(gh release view installer --json assets --jq '.assets[].name' | tr -d '\r')
fi
newest=""
if git fetch --quiet --depth 1 origin updates 2> /dev/null; then
  newest=$(git show FETCH_HEAD:latest.json)
elif grep -qxF latest.json <<< "$names"; then
  newest=$(gh release download installer --pattern latest.json --output -)
fi
if grep -qF "\"version\": \"$version\"" <<< "$newest"; then
  echo "::error::Version $version is out already. Raise it in apps/desktop/package.json first."
  exit 1
fi

export GIT_AUTHOR_NAME="github-actions[bot]" GIT_AUTHOR_EMAIL="41898282+github-actions[bot]@users.noreply.github.com"
export GIT_COMMITTER_NAME="$GIT_AUTHOR_NAME" GIT_COMMITTER_EMAIL="$GIT_AUTHOR_EMAIL"
app="feiye-$version.update"
blob=$(git hash-object -w --no-filters "$built")
commit=$(printf '100644 blob %s\t%s\n' "$blob" "$app" | git mktree | xargs git commit-tree -m "Feiye $version")

# What the app and the universal installer read to find the newest version. The address names the commit,
# so it goes on working for whoever read it just before the next version.
export VERSION="$version" SIGNATURE="$built.sig" FILE="$commit/$app"
node > target/latest.json <<'END'
const { VERSION, FILE, SIGNATURE, NOTES, GITHUB_REPOSITORY } = process.env
const file = {
  signature: require("fs").readFileSync(SIGNATURE, "utf8").trim(),
  url: `https://raw.githubusercontent.com/${GITHUB_REPOSITORY}/${FILE}`,
}
const platforms = { "windows-x86_64": file, "windows-x86_64-nsis": file }
console.log(JSON.stringify({ version: VERSION, notes: NOTES ?? "", pub_date: new Date().toISOString(), platforms }, null, 2))
END
list=$(git hash-object -w --no-filters target/latest.json)
commit=$(printf '100644 blob %s\t%s\n' "$blob" "$app" "$list" latest.json | git mktree | xargs git commit-tree -p "$commit" -m "Feiye $version is the newest")
if [ -z "$names" ] && ! gh release view installer > /dev/null 2>&1; then
  gh release create installer --draft --target "$GITHUB_SHA" --title "Universal Installer"
fi
gh release upload installer target/x86_64-pc-windows-msvc/release/feiye_setup_x64.exe --clobber
# Nobody is offered the version before this line, and everybody after it.
git push --quiet --force origin "$commit:refs/heads/updates"

# Versions up to 0.5.2 look for updates here. Once nobody has one any more, delete the file from the
# release and it stays away.
if grep -qxF latest.json <<< "$names"; then
  gh release upload installer target/latest.json --clobber
fi
gh release edit installer --draft=false --latest \
  --notes "Download **feiye_setup_x64.exe**. It always installs the newest version of Feiye."
# So that the source code on its page is this version's.
gh api --silent --method PATCH "repos/$GITHUB_REPOSITORY/git/refs/tags/installer" -f sha="$GITHUB_SHA" -F force=true ||
  echo "::warning::The source code on the release page is still the one before"

# Where versions used to lie.
for name in $names; do
  case "$name" in
    feiye-*.update | Feiye_*_x64-setup.exe) gh release delete-asset installer "$name" --yes ;;
  esac
done
