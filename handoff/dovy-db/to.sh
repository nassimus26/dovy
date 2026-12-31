#!/bin/bash
# to.sh PKG [FILTER]: tests of a db package of the 0.5.7 tree
cd /tmp/w/w57/db/$1; o=/tmp/w/t57-$(echo $1|tr / -).txt; timeout 580 /tmp/w/bin/${T:-dovy-own} test ${2:+"$2"} > $o 2>&1; grep "^FAIL\|test result\|^error" -A5 $o | tail -${3:-25} | sed "s/^/$1: /"
