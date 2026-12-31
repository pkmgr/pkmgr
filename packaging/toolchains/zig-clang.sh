#!/bin/sh
# shellcheck shell=sh
# - - - - - - - - - - - - - - - - - - - - - - - - -
##@Version           :  202612300743-git
# @@Author           :  Jason Hempstead
# @@Contact          :  git-admin@casjaysdev.pro
# @@License          :  WTFPL
# @@ReadME           :  README.md
# @@Copyright        :  Copyright: (c) 2026 Jason Hempstead, Casjays Developments
# @@Created          :  Wednesday, December 30, 2026 07:43 EST
# @@File             :  zig-clang.sh
# @@Description      :  Forward compiler arguments to Zig's C compiler.
# @@Changelog        :  Add the required project script metadata.
# @@TODO             :  None
# @@Other            :  Used for Windows ARM64 release cross-compilation.
# @@Resource         :  AI.md PART 5
# @@Terminal App     :  no
# @@sudo/root        :  no
# @@Template         :  shell/sh
# - - - - - - - - - - - - - - - - - - - - - - - - -
# shellcheck disable=SC1001,SC1003,SC2001,SC2003,SC2016,SC2031,SC2090,SC2115,SC2120,SC2155,SC2199,SC2229,SC2317,SC2329
# - - - - - - - - - - - - - - - - - - - - - - - - -
export VERSION="202612300743-git"
set -e

exec zig cc "$@"
