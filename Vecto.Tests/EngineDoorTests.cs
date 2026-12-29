using Vecto.Core;
using Xunit;

namespace Vecto.Tests;

/// <summary>What the user reads when something is wrong with the engine or the picture.</summary>
public class EngineDoorTests
{
    [Fact]
    public void AMissingOrForeignEngine_IsExplained()
    {
        Assert.Null(NativeEngine.ProblemWith(() => 2));
        Assert.Contains("missing", NativeEngine.ProblemWith(() => throw new DllNotFoundException("x")));
        Assert.Contains("does not belong to this version", NativeEngine.ProblemWith(() => 99));
        foreach (Exception e in new Exception[] { new BadImageFormatException(), new EntryPointNotFoundException() })
            Assert.Contains("does not fit", NativeEngine.ProblemWith(() => throw e));
    }

    [Theory]
    [InlineData(32768, 32768)]   // 2^32 bytes: 0 when counted in 32 bits
    [InlineData(40000, 30000)]
    public void AnImageBeyondTheLimit_IsRefused(int w, int h)
    {
        var e = Assert.Throws<ArgumentOutOfRangeException>(() => new RasterImage(w, h, []));
        Assert.Contains("too large", e.Message);
    }
}
