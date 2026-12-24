#!/bin/sh
# A home router: what leaves gets its address, and nothing comes in that was not asked for.
# With "hard", every destination sees another port, which rules out direct connections.
set -eu
wan=$(ip -o -4 addr | awk '/203\.0\.113\./ {print $2}')
flags=
[ "${1:-}" != hard ] || flags="random,fully-random"
nft -f - <<RULES
table ip nat {
    chain post { type nat hook postrouting priority srcnat; oifname "$wan" masquerade $flags; }
}
table ip filter {
    # Answering here would take the port away from the device that is about to use it.
    chain input { type filter hook input priority filter; iifname "$wan" drop; }
    chain forward {
        type filter hook forward priority filter; policy drop;
        ct state established,related accept
        iifname != "$wan" accept
    }
}
RULES
touch /ready
exec sleep infinity
