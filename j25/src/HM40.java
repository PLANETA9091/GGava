import java.util.HashMap;
import java.util.Map;
import java.util.ArrayList;
import java.util.List;

public class HM40 {
    public static void main(String[] args) {
        // 40 entries -> resize 16->32->64 with chain splits at each resize.
        Map<String, Integer> m = new HashMap<>();
        for (int i = 0; i < 40; i++) m.put("key" + i, i * 7);
        System.out.println("size=" + m.size());
        int missing = 0;
        for (int i = 0; i < 40; i++) {
            Integer v = m.get("key" + i);
            if (v == null || v != i * 7) missing++;
        }
        System.out.println("missing=" + missing);
        // forEach must visit each entry exactly once.
        List<String> seen = new ArrayList<>();
        m.forEach((k, v) -> seen.add(k + ":" + v));
        System.out.println("visits=" + seen.size());
        // Contains duplicates? (bin traversal bug symptom)
        long dups = seen.stream().distinct().count();
        System.out.println("distinct=" + dups);
        // Iteration order (bin-ascending) must match HotSpot exactly.
        System.out.println(m);
        // keySet + values iteration too.
        StringBuilder sb = new StringBuilder();
        for (String k : m.keySet()) sb.append(k).append(',');
        System.out.println(sb);
        // stress: remove some, re-put (dead-entry chain repair across resize)
        for (int i = 0; i < 10; i++) m.remove("key" + i);
        System.out.println("size2=" + m.size());
        for (int i = 100; i < 120; i++) m.put("key" + i, i);
        System.out.println("size3=" + m.size());
        int missing2 = 0;
        for (int i = 10; i < 40; i++) if (m.get("key" + i) == null) missing2++;
        for (int i = 100; i < 120; i++) if (m.get("key" + i) == null) missing2++;
        System.out.println("missing2=" + missing2);
        int n = 0;
        for (String k : m.keySet()) n++;
        System.out.println("visits2=" + n);
    }
}
