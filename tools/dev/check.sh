#!/bin/bash
# tools/dev/check.sh: everything a change has to pass before a pull request. For Git Bash on Windows; about a minute and a half, the first time four.
# Ends with "ALL GOOD" and code 0, or shows what is wrong and ends with code 1.
cd "$(dirname "$0")/../.." || exit 1
export PATH="$PATH:$HOME/.cargo/bin"
L=$(mktemp -d); bad=0
wrong() { bad=1; echo "WRONG: $1"; }

echo "1/2 building ..."
if ! dotnet build Vecto.sln -c Release --nologo -v q >"$L/build" 2>&1; then
  grep -E 'error|warning' "$L/build" | sort -u | head -20; echo "WRONG: the build"; exit 1   # the tests would use the old programs
fi

echo "2/2 testing ..."
(cd engine && cargo clippy --release --locked --all-targets -- -D warnings && cargo test --release --locked) >"$L/engine" 2>&1 & engine=$!
Vecto.App/bin/Release/net8.0-windows/Vecto.exe --smoke & app=$!
# every .NET test is in exactly one of these parts; side by side they take half the time
N=FullyQualifiedName; parts=()
part() { dotnet test Vecto.Tests -c Release --no-build --nologo --filter "$1" >"$L/net$2" 2>&1 & parts+=($!); }
part "$N~Tests.CenterlineTests.Cad|$N~Tests.CenterlineTests.Many|$N~Tests.CenterlineTests.Local" 0
part "$N~Tests.CenterlineTests.&$N!~CenterlineTests.Cad&$N!~CenterlineTests.Many&$N!~CenterlineTests.Local" 1
part "$N~Tests.CenterlineCircle" 2
part "$N~Tests.CenterlineLocalArc" 3
part "$N~Tests.CenterlineLocalJunction|$N~Tests.LineArt|$N~Tests.Dashed" 4
part "$N!~Tests.Centerline&$N!~Tests.LineArt&$N!~Tests.Dashed" 5
wait $engine || { grep -E '^error|FAILED|panicked|failed' "$L/engine" | head -20; wrong "the engine"; }
wait $app || { head -20 "$TEMP/vecto-smoke-error.log"; wrong "the app's self-test"; }
sum=0
for i in 0 1 2 3 4 5; do
  wait "${parts[$i]}" || { grep -A8 -E '^\s+Failed |error' "$L/net$i" | head -30; wrong "a .NET test"; }
  n=$(grep -oE 'Passed: +[0-9]+' "$L/net$i" | grep -oE '[0-9]+'); sum=$((sum + ${n:-0}))
done
echo "engine: $(grep -oE '[0-9]+ passed' "$L/engine" | head -1); .NET: $sum passed"
[ $bad = 0 ] && echo "ALL GOOD"; exit $bad
