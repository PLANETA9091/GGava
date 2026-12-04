import java.util.*;
import java.util.stream.Collectors;

public class Collections25b {
    public static void main(String[] args) {
        linkedList();
        arrayDeque();
        priorityQueue();
        collectionsUtils();
        arraysDeep();
        optional();
        mapCompute();
    }

    static void linkedList() {
        LinkedList<String> ll = new LinkedList<>();
        ll.add("a"); ll.addFirst("start"); ll.addLast("end");
        System.out.println(ll + " " + ll.getFirst() + " " + ll.getLast());
        ll.removeFirst(); ll.removeLast();
        System.out.println(ll + " " + ll.peek() + " " + ll.poll());
        ListIterator<String> it = ll.listIterator();
        while (it.hasNext()) { String s = it.next(); if (s.equals("a")) it.set("A"); }
        System.out.println(ll);
        ll.offer("x");
        System.out.println(ll.element() + " " + ll.size());
    }

    static void arrayDeque() {
        ArrayDeque<Integer> dq = new ArrayDeque<>();
        dq.push(1); dq.push(2); dq.addLast(3);
        System.out.println(dq + " " + dq.peekFirst() + " " + dq.peekLast());
        System.out.println(dq.pop() + " " + dq.pollLast() + " " + dq.size());
        dq.add(10); dq.offerFirst(20);
        System.out.println(dq.descendingIterator().hasNext());
        ArrayDeque<String> stack = new ArrayDeque<>();
        stack.push("a"); stack.push("b");
        System.out.println(stack.pop() + stack.pop());
    }

    static void priorityQueue() {
        PriorityQueue<Integer> pq = new PriorityQueue<>();
        pq.add(5); pq.add(1); pq.add(3);
        System.out.println(pq.poll() + " " + pq.peek() + " " + pq.size());
        PriorityQueue<String> pqs = new PriorityQueue<>(Collections.reverseOrder());
        pqs.add("b"); pqs.add("a"); pqs.add("c");
        System.out.println(pqs.poll());
    }

    static void collectionsUtils() {
        List<String> l = new ArrayList<>(Arrays.asList("b", "c", "a"));
        Collections.sort(l);
        System.out.println(l);
        Collections.reverse(l); Collections.swap(l, 0, 2);
        System.out.println(l);
        Collections.shuffle(l, new Random(42));
        Collections.sort(l, Comparator.comparing(String::toString).reversed());
        System.out.println(l);
        System.out.println(Collections.max(l) + " " + Collections.min(l) + " " + Collections.frequency(l, "a"));
        System.out.println(Collections.binarySearch(l, "b"));
        List<String> unmod = Collections.unmodifiableList(l);
        System.out.println(unmod.size() + " " + Collections.singletonList("s") + " " + Collections.emptyList());
        Map<String, Integer> syncMap = Collections.singletonMap("k", 1);
        System.out.println(syncMap);
        System.out.println(Collections.disjoint(l, Arrays.asList("z")) + " " + Collections.nCopies(3, "n"));
        Comparator<String> c = Comparator.comparingInt(String::length).thenComparing(Comparator.naturalOrder());
        System.out.println(c.compare("ab", "aa"));
    }

    static void arraysDeep() {
        int[] a = {3, 1, 2};
        Arrays.sort(a);
        System.out.println(Arrays.toString(a) + " " + Arrays.binarySearch(a, 2));
        int[] b = Arrays.copyOf(a, 5); int[] c = Arrays.copyOfRange(a, 1, 3);
        System.out.println(Arrays.toString(b) + " " + Arrays.toString(c));
        Arrays.fill(b, 7);
        System.out.println(Arrays.equals(a, c) + " " + Arrays.toString(b));
        int[][] deep = {{1, 2}, {3, 4}};
        System.out.println(Arrays.deepToString(deep) + " " + Arrays.deepEquals(deep, deep));
        Integer[] boxed = new Integer[3];
        for (int i = 0; i < 3; i++) boxed[i] = a[i];
        System.out.println(Arrays.toString(boxed) + " " + Arrays.asList("x", "y"));
        int[] big = new int[1000];
        Arrays.fill(big, 5);
        System.out.println(big.length + " " + big[500]);
        System.out.println(Arrays.toString(Arrays.stream(new int[]{1,2,3}).map(x -> x * 2).toArray()));
        System.out.println(Arrays.stream(new int[]{5,1,9}).filter(x -> x > 4).sum());
        System.out.println(Arrays.stream(new int[]{2,1}).boxed().count());
    }

    static void optional() {
        Optional<String> o1 = Optional.of("v");
        Optional<String> o2 = Optional.empty();
        System.out.println(o1.isPresent() + " " + o2.isEmpty() + " " + o1.get());
        System.out.println(o2.orElse("dflt") + " " + o1.filter(s -> s.length() > 1).orElse("f"));
        System.out.println(o1.map(String::toUpperCase).orElseThrow());
        o1.ifPresent(s -> System.out.println("present:" + s));
        System.out.println(Optional.ofNullable((String) null).orElseGet(() -> "lazy") + " " + Optional.of(1).stream().count());
    }

    static void mapCompute() {
        Map<String, Integer> m = new HashMap<>();
        m.put("a", 1);
        m.merge("a", 2, Integer::sum);
        m.merge("b", 1, Integer::sum);
        m.computeIfAbsent("c", k -> 42);
        m.compute("a", (k, v) -> v == null ? 0 : v * 10);
        m.putIfAbsent("d", 4);
        System.out.println(m.getOrDefault("z", -1) + " " + m);
        m.forEach((k, v) -> System.out.print(k + v + " "));
        System.out.println();
        System.out.println(m.computeIfPresent("zz", (k, v) -> 1) + " " + m.containsKey("d"));
        m.replaceAll((k, v) -> v + 1);
        System.out.println(m);
        TreeMap<String, Integer> tree = new TreeMap<>();
        tree.put("b", 1); tree.put("a", 2); tree.put("c", 3);
        System.out.println(tree.floorKey("bb") + " " + tree.ceilingKey("bb") + " " + tree.descendingKeySet());
        LinkedHashMap<String, Integer> lhm = new LinkedHashMap<>();
        lhm.put("x", 1); lhm.put("y", 2);
        System.out.println(lhm + " " + lhm.keySet().iterator().next());
        System.out.println(tree.entrySet().stream().map(e -> e.getKey() + "=" + e.getValue()).collect(Collectors.joining(",")));
    }
}
