import com.google.gson.*;
import java.io.*;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.util.stream.*;
public class OpsProbe {
    public static void main(String[] a) throws Exception {
        String p = "/home/z/my-project/GGava/mc-test/mc-classes/data/minecraft/block_transformer/hoe.json";
        JsonElement e = net.minecraft.util.StrictJsonParser.parse(new BufferedReader(new InputStreamReader(Files.newInputStream(Path.of(p)), StandardCharsets.UTF_8)));
        JsonArray top = e.getAsJsonArray();
        int tries = 0, bad = 0;
        for (int i = 0; i < top.size(); i++) {
            JsonObject r0 = top.get(i).getAsJsonObject();
            JsonElement bsp = r0.get("block_state_provider");
            if (bsp == null || !bsp.isJsonObject()) continue;
            JsonElement rulesE = bsp.getAsJsonObject().get("rules");
            if (rulesE == null || !rulesE.isJsonArray()) continue;
            JsonArray rules = rulesE.getAsJsonArray();
            for (int j = 0; j < rules.size(); j++) {
                JsonObject rule = rules.get(j).getAsJsonObject();
                JsonElement it = rule.get("if_true");
                if (it == null || !it.isJsonObject()) continue;
                JsonElement predsE = it.getAsJsonObject().get("predicates");
                if (predsE == null || !predsE.isJsonArray()) continue;
                JsonArray preds = predsE.getAsJsonArray();
                for (int k = 0; k < preds.size(); k++) {
                    JsonObject pr = preds.get(k).getAsJsonObject();
                    if (pr.has("offset")) {
                        tries++;
                        JsonElement off = pr.get("offset");
                        JsonArray oa = off.getAsJsonArray();
                        StringBuilder vals = new StringBuilder("[");
                        for (int q = 0; q < oa.size(); q++) vals.append(oa.get(q).getAsNumber().intValue()).append(",");
                        vals.append("]");
                        try {
                            int sum = com.mojang.serialization.JsonOps.INSTANCE.getIntStream(off).getOrThrow().sum();
                            System.out.println("try" + tries + " " + vals + " sum=" + sum);
                        } catch (Throwable t) {
                            bad++;
                            System.out.println("try" + tries + " " + vals + " DECODE FAIL: " + t.getClass().getName());
                        }
                    }
                }
            }
        }
        System.out.println("tries=" + tries + " bad=" + bad + " DONE");
    }
}
