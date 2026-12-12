import com.mojang.serialization.JsonOps;
import com.google.gson.JsonElement;
import net.minecraft.core.component.BlockTransformer;
import net.minecraft.server.Bootstrap;
import net.minecraft.util.StrictJsonParser;
import java.nio.file.*;

public class CodecRepro {
    public static void main(String[] args) throws Exception {
        net.minecraft.SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        String text = Files.readString(Path.of("mc-test/mc-classes/data/minecraft/block_transformer/axe.json"));
        for (int i = 0; i < 3; i++) {
            JsonElement e = StrictJsonParser.parse(text);
            var r = BlockTransformer.DIRECT_CODEC.parse(JsonOps.INSTANCE, e);
            String msg;
            if (r.result().isPresent()) {
                msg = "ok transforms=" + r.result().get().transforms().size();
            } else {
                String err = String.valueOf(r.error().map(Object::toString).orElse("?"));
                msg = "ERR " + (err.length() > 150 ? err.substring(0, 150) : err);
            }
            System.out.println("iter " + i + ": " + msg);
        }
    }
}
