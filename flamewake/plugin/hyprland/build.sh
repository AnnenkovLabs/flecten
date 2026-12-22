#!/bin/sh
set -e
cd "$(dirname "$0")"
g++ -std=c++26 -shared -fPIC -fno-gnu-unique flamewake.cpp -o flamewake.so $(pkg-config --cflags hyprland) $(pkg-config --cflags --libs glib-2.0 xkbcommon)
