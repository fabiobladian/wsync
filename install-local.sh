#!/bin/zsh
# Installs this build of WSync (app, CLI, Studio plugin) over the current one.
#   ./install-local.sh            install, unless an agent or playtest is active
#   ./install-local.sh --check    only say whether it would install
#   ./install-local.sh --force    install even if something looks active
#   ./install-local.sh --undo     put the last backup back
set -eu
here=${0:A:h}
# scripts/stage-local-macos.sh builds and verifies it here
new_app=$here/target/local/WSync.app
app=/Applications/WSync.app
cli=$HOME/.wsync/bin/wsync
plugin=$HOME/Documents/Roblox/Plugins/WSync.rbxm
state="$HOME/Library/Application Support/WSync/state.json"
backups=$HOME/Documents/wsync-backups
mode=${1:-install}

served() { ps -axo command | sed -nE 's/.*wsync daemon start --project (.*) --managed-by.*/\1/p' | while read -r dir; do [[ -d $dir/src ]] && echo $dir; done; true }

stop_app() {
	osascript -e 'tell application id "dev.wsync.desktop" to quit' >/dev/null 2>&1 || true
	for _ in {1..30}; do pgrep -f "$app/Contents/MacOS/" >/dev/null || return 0; sleep 1; done
	echo "WSync did not quit; nothing was changed. Close it and run this again."; exit 1
}

# Removed first: macOS kills a signed binary that was overwritten in place
put() { rm -rf "$2"; ditto "$1" "$2" }

if [[ $mode == --undo ]]; then
	last=$(ls -1d $backups/*(/N) | tail -1)
	[[ -n $last ]] || { echo "No backup to restore"; exit 1 }
	stop_app
	put $last/WSync.app $app; put $last/wsync $cli; put $last/WSync.rbxm $plugin
	open $app
	echo "Restored the version from $last"; exit 0
fi

for file in $new_app/Contents/MacOS/wsync $new_app/Contents/Resources/WSync.rbxm $app $cli $plugin; do
	[[ -e $file ]] || { echo "Missing: $file"; exit 1 }
done

busy=()
served | while read -r project; do
	$cli playtest status --project $project 2>/dev/null | grep -qiE 'running|starting' && busy+=("a playtest in ${project:t}")
done
for log in $(find ~/.claude/projects ~/.codex/sessions -name '*.jsonl' -mmin -3 ! -path '*t3-scratch*' 2>/dev/null); do
	tail -c 400000 $log | grep -q 'RobloxProjects' && busy+=("an agent: ${log:h:t}")
done

if (( $#busy )); then
	echo "Active right now:"; printf '  %s\n' ${(u)busy}
	[[ $mode == --force ]] || { echo "Nothing was changed."; exit 1 }
fi
[[ $mode == --check ]] && { echo "Nothing is active: ready to install."; exit 0 }

backup=$backups/$(date +%Y-%m-%d-%H%M%S)
mkdir -p $backup/src
ditto $app $backup/WSync.app; ditto $cli $backup/wsync; ditto $plugin $backup/WSync.rbxm; cp "$state" $backup/
# The first connect has no sync history yet, so Studio wins any difference
for project in $HOME/Documents/RobloxProjects/*(/N); do
	[[ -f $project/default.project.json && -d $project/src ]] && ditto $project/src $backup/src/${project:t}
done
echo "Backed up to $backup"

stop_app
put $new_app $app
put $new_app/Contents/MacOS/wsync $cli
put $new_app/Contents/Resources/WSync.rbxm $plugin
open $app

osascript -e 'tell application "System Events" to if not (exists login item "WSync") then make login item at end with properties {path:"/Applications/WSync.app", hidden:true}' >/dev/null \
	&& echo "WSync opens at login" || echo "Could not add the login item (System Settings > General > Login Items)"
echo "Installed. Studios that are open keep the old plugin and stay disconnected: save each place, then close and reopen it. To go back: $here/install-local.sh --undo"
