import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

public class JSON25 {
    record JPair(String key, Object value) {}

    static class Parser {
        final String s;
        int i = 0;
        Parser(String s) { this.s = s; }
        void ws() { while (i < s.length() && Character.isWhitespace(s.charAt(i))) i++; }
        Object parse() {
            ws();
            char c = s.charAt(i);
            if (c == '{') return obj();
            if (c == '[') return arr();
            if (c == '"') return string();
            if (c == 't') { i += 4; return Boolean.TRUE; }
            if (c == 'f') { i += 5; return Boolean.FALSE; }
            return number();
        }
        Map<String, Object> obj() {
            Map<String, Object> m = new LinkedHashMap<>();
            i++;
            ws();
            if (s.charAt(i) == '}') { i++; return m; }
            while (true) {
                ws();
                String k = string();
                ws();
                i++; // ':'
                m.put(k, parse());
                ws();
                char d = s.charAt(i++);
                if (d == '}') break;
            }
            return m;
        }
        List<Object> arr() {
            List<Object> l = new ArrayList<>();
            i++;
            ws();
            if (s.charAt(i) == ']') { i++; return l; }
            while (true) {
                l.add(parse());
                ws();
                char d = s.charAt(i++);
                if (d == ']') break;
            }
            return l;
        }
        String string() {
            i++; // '"'
            StringBuilder sb = new StringBuilder();
            while (s.charAt(i) != '"') {
                char c = s.charAt(i);
                if (c == '\\') {
                    i++;
                    char e = s.charAt(i);
                    sb.append(switch (e) { case 'n' -> '\n'; case 't' -> '\t'; default -> e; });
                } else {
                    sb.append(c);
                }
                i++;
            }
            i++; // closing '"'
            return sb.toString();
        }
        Object number() {
            int start = i;
            while (i < s.length() && "+-0123456789.eE".indexOf(s.charAt(i)) >= 0) i++;
            String t = s.substring(start, i);
            if (t.contains(".") || t.contains("e") || t.contains("E")) return Double.parseDouble(t);
            return Long.parseLong(t);
        }
    }

    public static void main(String[] args) {
        String json = """
            {"name": "ggava", "version": 25, "fast": true, "tags": ["a", "b"],
             "nested": {"x": 1.5, "y": -2}, "empty": {}}""";
        Parser p = new Parser(json);
        Map<String, Object> root = (Map<String, Object>) p.parse();
        System.out.println(root.get("name") + " v" + root.get("version"));
        System.out.println(root.get("fast"));
        List<Object> tags = (List<Object>) root.get("tags");
        System.out.println("tags=" + tags.size() + " first=" + tags.get(0));
        Map<String, Object> nested = (Map<String, Object>) root.get("nested");
        System.out.println("x=" + nested.get("x") + " y=" + nested.get("y"));
        System.out.println("empty=" + root.get("empty").toString());

        // round-trip: build and dump
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("ok", true);
        out.put("n", 42);
        out.put("pi", 3.25);
        StringBuilder sb = new StringBuilder("{");
        boolean first = true;
        for (Map.Entry<String, Object> e : out.entrySet()) {
            if (!first) sb.append(", ");
            first = false;
            sb.append("\"").append(e.getKey()).append("\": ");
            Object v = e.getValue();
            if (v instanceof Double d) sb.append(d);
            else sb.append(v);
        }
        sb.append("}");
        System.out.println(sb);
    }
}
