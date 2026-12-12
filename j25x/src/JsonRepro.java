import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import net.minecraft.util.StrictJsonParser;

public class JsonRepro {
    public static void main(String[] args) throws Exception {
        String json = "{\"b\":true,\"b2\":false,\"s\":\"hello\",\"n\":42,\"arr\":[false,true],\"obj\":{\"inner\":true}}";
        JsonElement e = StrictJsonParser.parse(json);
        JsonObject o = e.getAsJsonObject();
        System.out.println("b=" + o.get("b").getAsBoolean());
        System.out.println("b2=" + o.get("b2").getAsBoolean());
        System.out.println("s=" + o.get("s").getAsString());
        System.out.println("n=" + o.get("n").getAsInt());
        System.out.println("arr0=" + o.get("arr").getAsJsonArray().get(0).getAsBoolean());
        System.out.println("arr1=" + o.get("arr").getAsJsonArray().get(1).getAsBoolean());
        System.out.println("inner=" + o.get("obj").getAsJsonObject().get("inner").getAsBoolean());
        System.out.println("hasB=" + o.has("b"));
        System.out.println("size=" + o.entrySet().size());
    }
}
