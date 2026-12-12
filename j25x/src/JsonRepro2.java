import com.google.gson.*;
import net.minecraft.util.StrictJsonParser;
import java.nio.file.*;

public class JsonRepro2 {
    static int total = 0, empty = 0;
    static void walk(JsonElement e) {
        if (e.isJsonObject()) {
            for (var en : e.getAsJsonObject().entrySet()) {
                if (en.getKey().isEmpty()) { System.out.println("EMPTY KEY among " + total); empty++; }
                walk(en.getValue());
            }
        } else if (e.isJsonArray()) {
            for (JsonElement x : e.getAsJsonArray()) walk(x);
        } else if (e.isJsonPrimitive()) {
            total++;
            String s = e.getAsJsonPrimitive().getAsString();
            if (s.isEmpty() && !e.getAsJsonPrimitive().isBoolean()) {
                if (empty < 10) System.out.println("EMPTY primitive #" + total);
                empty++;
            }
        }
    }
    public static void main(String[] args) throws Exception {
        String text = Files.readString(Path.of("mc-test/mc-classes/data/minecraft/block_transformer/axe.json"));
        for (int i = 0; i < 3; i++) {
            total = 0; empty = 0;
            JsonElement e = StrictJsonParser.parse(text);
            walk(e);
            System.out.println("iter " + i + ": primitives=" + total + " empty=" + empty);
        }
    }
}
