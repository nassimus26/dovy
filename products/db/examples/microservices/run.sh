#!/bin/sh
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
#
# Three services, three databases: accounts owns the customers and
# publishes them to billing and shipping, each of which keeps its own copy
# under its own name. Then the data map of the three is written.
#   ./run.sh            (needs `dovy` on PATH, or DOVY=/path/to/dovy)
set -e
cd "$(dirname "$0")"
DOVY=${DOVY:-dovy}
for svc in accounts billing shipping; do
    (cd $svc && "$DOVY" build -o target/$svc >/dev/null)
done
rm -rf accounts/target/data billing/target/data shipping/target/data
# Each consumer proves who it is with the password the owner configured.
(cd accounts && ./target/accounts) &
sleep 1
(cd billing && ACCOUNTS_SYNC_PASSWORD=billing-demo ./target/billing) &
(cd shipping && ACCOUNTS_SYNC_PASSWORD=shipping-demo ./target/shipping) &
wait
(cd accounts && "$DOVY" doc --data --with ../billing --with ../shipping --title "Customers across services" -o ../datamap.html)
echo "data map: $(pwd)/datamap.html"
