#!/bin/sh
args=""
skip=0
for a in "$@"; do args="$args '$a'"; done
eval exec ld64.lld-21 -L/home/stela/anxrun/stubs -undefined dynamic_lookup $args
