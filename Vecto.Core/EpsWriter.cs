using System.Text;

namespace Vecto.Core;

/// <summary>
/// Encapsulated PostScript, for print shops, cutters and older drawing programs. The drawing is the one of
/// <see cref="PdfWriter"/>, word for word: a few lines in front of it teach PostScript the short names of PDF. Colour
/// fades need PostScript level 3 (every program since about 1998); a drawing without any says level 2.
/// </summary>
public static class EpsWriter
{
    /// <param name="closed">Closes the light lines between shapes with thin lines under them (<see cref="Seams"/>).</param>
    public static void Write(VectorDocument doc, string path, bool closed = false) => File.WriteAllText(path, Write(doc, closed), Encoding.ASCII);

    public static string Write(VectorDocument doc, bool closed = false)
    {
        double scale = PdfWriter.Scale(doc), width = doc.Width * scale, height = doc.Height * scale;
        var gradients = PdfWriter.Gradients(doc);
        var eps = new StringBuilder("%!PS-Adobe-3.0 EPSF-3.0\n");
        eps.Append(FormattableString.Invariant($"%%BoundingBox: 0 0 {Math.Ceiling(width - 1e-6):0} {Math.Ceiling(height - 1e-6):0}\n"));
        eps.Append($"%%HiResBoundingBox: 0 0 {PdfWriter.N(width)} {PdfWriter.N(height)}\n");
        eps.Append(gradients.Count > 0 ? "%%LanguageLevel: 3\n" : "%%LanguageLevel: 2\n");
        eps.Append("""
            %%Creator: Vecto
            %%EndComments
            %%BeginProlog
            40 dict begin
            /m {moveto} bind def /l {lineto} bind def /c {curveto} bind def /h {closepath} bind def
            /f {fill} bind def /S {stroke} bind def
            /rg {setrgbcolor} bind def /RG {setrgbcolor} bind def
            /w {setlinewidth} bind def /J {setlinecap} bind def /j {setlinejoin} bind def /d {setdash} bind def
            /cm {6 array astore concat} bind def
            /cs {pop} bind def /CS {pop} bind def /scn {load setpattern} bind def /SCN {load setpattern} bind def
            %%EndProlog
            gsave

            """.ReplaceLineEndings("\n"));
        foreach (int i in gradients)
        {
            var (shading, matrix) = PdfWriter.Shading(doc.Palette[i].Gradient!, doc.Height, scale);
            // no line of an EPS may be longer than 255 characters
            eps.Append('/').Append(PdfWriter.PatternName(i)).Append("\n<< /PatternType 2 /Shading ").Append(shading.Replace("<<", "\n<<").Replace(" /Function ", "\n/Function"))
                .Append(" >>\n").Append(matrix).Append("\nmakepattern def\n");
        }
        eps.Append(PdfWriter.Content(doc, closed));
        eps.Append("grestore\nend\nshowpage\n%%EOF\n");
        return eps.ToString();
    }
}
