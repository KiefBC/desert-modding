# mdBook passes [context, book]. Skip private chapters before expanding includes.
set -eu
if [ "${1:-}" = supports ]; then exit 0; fi
if [ -f reference-ledger.md ]; then
    exec jq '.[1]'
fi
exec jq '.[1] | .items |= map(
    select((.Chapter.path // "" | startswith("re/")) or
           (.PartTitle // "" | endswith("(local only)")) | not)
)'
