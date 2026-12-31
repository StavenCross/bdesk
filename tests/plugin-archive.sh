set -euo pipefail
host=$(realpath "$1")
dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
cd "$dir"
export HOME=$dir XDG_DATA_HOME=$dir/data XDG_CONFIG_HOME=$dir/config
plugins=$dir/data/bdesk/plugins
printf '{"api":1,"id":"demo","version":"1","executable":"run","commands":{"ping":{"description":"ping","arguments":{}}}}' >plugin.json
printf '#!/bin/sh\ncat >/dev/null\necho \x27{"status":"ok","data":"pong"}\x27\n' >run
chmod +x run
tar czf demo.tar.gz plugin.json run
b(){ "$host" plugin "$@"; }
reject(){ if b "$@" </dev/null >/dev/null;then echo "accepted $1 $2";exit 1;fi; }
b install demo.tar.gz |jq -e '.data.enabled==false'
reject install demo.tar.gz
reject demo ping
b enable demo >/dev/null
b demo ping </dev/null|jq -e '.data=="pong"'
b disable demo >/dev/null
reject demo ping
touch "$plugins/demo/local"; reject remove demo; rm "$plugins/demo/local"
b remove demo | jq -e '.data.removed'
test ! -e "$plugins/demo"
mkdir "$plugins/demo"
cp plugin.json run "$plugins/demo/"
reject remove demo
test -f "$plugins/demo/run"
mv "$plugins/demo" manual
ln -s run sym; ln run hard; mkfifo pipe
for file in sym hard pipe run;do tar czf bad.tar.gz plugin.json run "$file";reject install bad.tar.gz;done
tar czf bad.tar.gz --transform='s,^run$,../run,' plugin.json run
reject install bad.tar.gz
truncate -s 68000000 big; tar czf bad.tar.gz plugin.json run big;reject install bad.tar.gz
test ! -e "$plugins/demo"
b install demo.tar.gz >/dev/null
b remove demo >/dev/null
echo lifecycle-ok
# Interrupted removal must not prevent a fresh install.
b install demo.tar.gz >/dev/null
mv "$plugins/demo" saved
b install demo.tar.gz >/dev/null
b remove demo >/dev/null
