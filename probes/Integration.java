import java.util.*;

public class Integration {
    // A small JSON-ish serializer/deserializer built on maps + lists.
    public static void main(String[] args) {
        Map<String, Object> doc = new LinkedHashMap<>();
        doc.put("name", "ggava");
        doc.put("version", 1);
        doc.put("ratio", 0.75);
        doc.put("ok", true);

        List<Object> tags = new ArrayList<>();
        tags.add("jvm");
        tags.add("rust");
        tags.add(42);
        doc.put("tags", tags);

        Map<String, Object> nested = new LinkedHashMap<>();
        nested.put("deep", List.of("a", 2, false));
        nested.put("empty", new LinkedHashMap<>());
        doc.put("nested", nested);

        String json = serialize(doc);
        System.out.println(json);

        // word frequency via streams + maps
        String text = "the quick brown fox the lazy dog the fox";
        Map<String, Integer> freq = new TreeMap<>();
        for (String w : text.split(" ")) {
            freq.merge(w, 1, Integer::sum);
        }
        System.out.println(freq);

        // top-2 by count using streams
        List<String> top = freq.entrySet().stream()
                .sorted((a, b) -> b.getValue() - a.getValue())
                .limit(2)
                .map(Map.Entry::getKey)
                .collect(java.util.stream.Collectors.toList());
        System.out.println(top);

        // a tiny state machine over a string
        String in = "a(b(c))d";
        int depth = 0, maxDepth = 0;
        for (char c : in.toCharArray()) {
            if (c == '(') { depth++; maxDepth = Math.max(maxDepth, depth); }
            if (c == ')') depth--;
        }
        System.out.println(maxDepth + "/" + depth);

        // fib + memoization
        Map<Integer, Long> memo = new HashMap<>();
        System.out.println(fib(20, memo));
        System.out.println(memo.size());

        // string building pipeline
        List<String> words = List.of("Gamma", "beta", "ALPHA");
        String out = words.stream()
                .map(String::toLowerCase)
                .sorted()
                .collect(java.util.stream.Collectors.joining("+"));
        System.out.println(out);

        // matrix multiply (2x2)
        int[][] A = {{1, 2}, {3, 4}};
        int[][] B = {{5, 6}, {7, 8}};
        int[][] C = new int[2][2];
        for (int i = 0; i < 2; i++)
            for (int j = 0; j < 2; j++)
                for (int k = 0; k < 2; k++)
                    C[i][j] += A[i][k] * B[k][j];
        System.out.println(C[0][0] + " " + C[0][1] + " " + C[1][0] + " " + C[1][1]);
    }

    static String serialize(Object o) {
        StringBuilder sb = new StringBuilder();
        ser(o, sb);
        return sb.toString();
    }

    @SuppressWarnings("unchecked")
    static void ser(Object o, StringBuilder sb) {
        if (o instanceof Map<?, ?> m) {
            sb.append('{');
            boolean first = true;
            for (Map.Entry<?, ?> e : m.entrySet()) {
                if (!first) sb.append(',');
                first = false;
                sb.append('"').append(e.getKey()).append("\":");
                ser(e.getValue(), sb);
            }
            sb.append('}');
        } else if (o instanceof List<?> l) {
            sb.append('[');
            boolean first = true;
            for (Object x : l) {
                if (!first) sb.append(',');
                first = false;
                ser(x, sb);
            }
            sb.append(']');
        } else if (o instanceof String s) {
            sb.append('"').append(s).append('"');
        } else if (o instanceof Boolean b) {
            sb.append(b ? "true" : "false");
        } else {
            sb.append(o);
        }
    }

    static long fib(int n, Map<Integer, Long> memo) {
        if (n < 2) return n;
        if (memo.containsKey(n)) return memo.get(n);
        long v = fib(n - 1, memo) + fib(n - 2, memo);
        memo.put(n, v);
        return v;
    }
}
