using System.IO;
using System.Runtime.InteropServices;
using System.Runtime.InteropServices.ComTypes;
using System.Text;
using System.Windows;
using IDataObject = System.Windows.IDataObject;

namespace Vecto.App;

/// <summary>
/// A picture dragged out of a browser or a mail program. It is no file yet: the other program promises a name
/// ("FileGroupDescriptorW") and hands over the content ("FileContents") when it is asked for it.
/// </summary>
internal static class PromisedFile
{
    const string Names = "FileGroupDescriptorW", Contents = "FileContents";
    const int NameAt = 4 + 72, NameBytes = 520;   // the count, and then the first FILEDESCRIPTORW

    public static bool In(IDataObject data) => data.GetDataPresent(Names) && data.GetDataPresent(Contents);

    /// <summary>The first file that was promised, or null when it does not come.</summary>
    public static (string Name, byte[] Content)? Take(IDataObject data)
    {
        try
        {
            if (!In(data) || data.GetData(Names) is not MemoryStream names || names.Length < NameAt + NameBytes) return null;
            var name = Encoding.Unicode.GetString(names.ToArray(), NameAt, NameBytes).Split('\0')[0];
            var content = Read((System.Runtime.InteropServices.ComTypes.IDataObject)data);
            return content.Length > 0 ? (Path.GetFileName(name), content) : null;
        }
        catch (Exception e) when (e is COMException or ExternalException or InvalidCastException or NotSupportedException)
        {
            return null;
        }
    }

    // WPF asks without the number of the file, and browsers do not answer that
    static byte[] Read(System.Runtime.InteropServices.ComTypes.IDataObject data)
    {
        var wanted = new FORMATETC
        {
            cfFormat = unchecked((short)DataFormats.GetDataFormat(Contents).Id), dwAspect = DVASPECT.DVASPECT_CONTENT, lindex = 0,
            tymed = TYMED.TYMED_ISTREAM | TYMED.TYMED_HGLOBAL,
        };
        data.GetData(ref wanted, out var medium);
        try
        {
            if (medium.tymed == TYMED.TYMED_HGLOBAL)
            {
                var bytes = new byte[(int)GlobalSize(medium.unionmember)];
                Marshal.Copy(GlobalLock(medium.unionmember), bytes, 0, bytes.Length);
                GlobalUnlock(medium.unionmember);
                return bytes;
            }
            var stream = (IStream)Marshal.GetObjectForIUnknown(medium.unionmember);
            var all = new MemoryStream();
            var part = new byte[1 << 16];
            nint read = Marshal.AllocCoTaskMem(sizeof(int));
            try
            {
                for (int n; ; all.Write(part, 0, n))
                {
                    stream.Read(part, part.Length, read);
                    if ((n = Marshal.ReadInt32(read)) <= 0) return all.ToArray();
                }
            }
            finally
            {
                Marshal.FreeCoTaskMem(read);
                Marshal.ReleaseComObject(stream);
            }
        }
        finally
        {
            ReleaseStgMedium(ref medium);
        }
    }

    [DllImport("kernel32.dll")]
    static extern nint GlobalLock(nint memory);
    [DllImport("kernel32.dll")]
    static extern bool GlobalUnlock(nint memory);
    [DllImport("kernel32.dll")]
    static extern nuint GlobalSize(nint memory);
    [DllImport("ole32.dll")]
    static extern void ReleaseStgMedium(ref STGMEDIUM medium);
}
