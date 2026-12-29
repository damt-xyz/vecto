# Line drawings with known answers

Three technical drawings (a machined part, a floor plan, a wheel with cross-hatching), made by a program, so every line,
arc and circle in them is known. Each exists clean and with the blur, noise, uneven light and JPEG marks of a scan.

```
mkdir work && cd work
python ../draw.py
python ../grade.py ../../../Vecto.Cli/bin/Release/net8.0/vecto.exe
```

`found 712/714, one clean line 98%` means: 712 of the 714 known pieces are covered by strokes, and 98 % by a single one
with the right ends. Look at `out/*.view.png` as well: the numbers say nothing about lettering, arrowheads or extra lines.
