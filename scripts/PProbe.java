import net.minecraft.SharedConstants;
import net.minecraft.server.packs.VanillaPackResources;
import net.minecraft.server.packs.repository.ServerPacksSource;
import net.minecraft.server.packs.resources.ResourceManager;

public class PProbe {
    public static void main(String[] a) throws Throwable {
        SharedConstants.tryDetectVersion();
        VanillaPackResources p = ServerPacksSource.createVanillaPackSource();
        System.out.println("pack=" + p.getClass().getName());
        ResourceManager rm = p.asResourceManager();
        System.out.println("namespaces=" + rm.getNamespaces());
        var ids = rm.listResources("worldgen/density_function", id -> true);
        System.out.println("density_function count=" + ids.size());
        int k = 0;
        for (var e : ids.entrySet()) {
            if (k++ < 4) System.out.println("res: " + e.getKey());
        }
        var all = rm.listResources("", id -> true);
        System.out.println("total=" + all.size());
        System.out.println("done");
    }
}
