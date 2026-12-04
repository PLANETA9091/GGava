import java.util.*;

public class SH {
    static class StateH<O, S extends StateH<O, S>> {
        protected final O owner;
        private final String[] keys;
        private final Comparable<?>[] values;
        private S[][] neighbors;
        protected StateH(O o, String[] k, Comparable<?>[] v) { owner = o; keys = k; values = v; }
        void initializeNeighbors(S[][] n) {
            if (neighbors != null) throw new IllegalStateException();
            neighbors = n;
        }
        S[][] neighbors() { return neighbors; }
        String[] keys() { return keys; }
        Comparable<?>[] values() { return values; }
    }

    static class BlockS extends StateH<BlockS, BlockS> {
        BlockS(String[] k, Comparable<?>[] v) { super(null, k, v); }
    }

    public static void main(String[] a) {
        String[] keys = {"age", "stage"};
        List<List<Comparable<?>>> combos = List.of(
                List.of(0, 0), List.of(0, 1), List.of(1, 0), List.of(1, 1));
        List<BlockS> states = new ArrayList<>();
        for (List<Comparable<?>> c : combos) {
            states.add(new BlockS(keys, c.toArray(new Comparable<?>[0])));
        }
        for (BlockS s : states) s.initializeNeighbors(new BlockS[2][]);
        StringBuilder sb = new StringBuilder();
        for (BlockS s : states) {
            sb.append(s.neighbors() == null ? "NULL " : "SET ");
            sb.append(s.owner).append(" keys=").append(s.keys().length);
            sb.append(" vals=").append(Arrays.toString(s.values())).append('\n');
        }
        System.out.print(sb);
        System.out.println("ok");
    }
}
