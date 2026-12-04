import java.util.ArrayList;
import java.util.HashMap;
public class Lists {
    public static void main(String[] a) {
        ArrayList<Integer> list = new ArrayList<>();
        for (int i = 0; i < 50000; i++) list.add(i);
        long sum = 0;
        for (int i = 0; i < list.size(); i++) sum += list.get(i);
        HashMap<String, Integer> map = new HashMap<>();
        for (int i = 0; i < 20000; i++) map.put("k" + i, i);
        long sum2 = 0;
        for (int i = 0; i < 20000; i++) sum2 += map.get("k" + i);
        System.out.println(sum + sum2);
    }
}
