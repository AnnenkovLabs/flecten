d=$(mktemp -d); d=$(cd $d && pwd -P); cd $d
base='(version 1)(deny default)(allow process-exec)(allow process-fork)(allow signal (target self))(allow sysctl-read)(allow mach-lookup)(allow file-read* (literal "/") (subpath "/System") (subpath "/Library") (subpath "/usr") (subpath "/bin") (subpath "/private/etc") (subpath "/etc") (subpath "/private/var/db/dyld") (literal "/dev/null") (literal "/dev/zero") (subpath "/dev/fd") (literal "/dev/stdin") (literal "/dev/tty") (literal "/private/var/select/sh") X)(allow file-write* (literal "/dev/null") (literal "/dev/tty") (subpath "/dev/fd") (literal "/dev/stdout") (literal "/dev/stderr"))'
try(){ echo "--- $1"; p="${base/ X/ $2}$3"; script -q /dev/null sandbox-exec -p "$p" /bin/sh -c 'tty; test -t 0 && echo isatty; echo e >/dev/stderr; head -c 5 /dev/zero | wc -c; stty size' </dev/null 2>&1 | head -12; }
r='(regex #"^/dev/ttys[0-9]+$")'
try plain "" ""
try meta "" "(allow file-ioctl file-read-metadata (literal \"/dev\") $r)"
try readdev '(literal "/dev")' "(allow file-ioctl $r)"
try readtty "$r" "(allow file-ioctl $r)"
try both "(literal \"/dev\") $r (literal \"/dev/stdout\") (literal \"/dev/stderr\")" "(allow file-ioctl $r)"
try bothw "(literal \"/dev\") $r (literal \"/dev/stdout\") (literal \"/dev/stderr\")" "(allow file-ioctl $r)(allow file-write* $r)"
try alldev '(subpath "/dev")' '(allow file-ioctl)(allow file-write* (subpath "/dev"))'
echo "--- order"; /bin/sh -c "echo HEAD_LINE; head -c 3000000 /dev/zero | tr '\\0' x; echo; echo TAIL_ERROR" | head -c 60; echo; LC_ALL=C /bin/sh -c "echo HEAD_LINE; head -c 3000 /dev/zero | tr '\\0' x" | head -c 40
