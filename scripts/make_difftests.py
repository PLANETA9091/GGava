#!/usr/bin/env python3
"""Generates the 19 differential test sources into /tmp/dt/src.
Each test prints deterministic lines; the gate compares GGava vs HotSpot."""
import os
D = "/tmp/dt/src"
os.makedirs(D, exist_ok=True)

TESTS = {}

TESTS["StrT"] = r'''
public class StrT {
    public static void main(String[] a) {
        String s = "Hello GGava World";
        System.out.println(s.length());
        System.out.println(s.toUpperCase());
        System.out.println(s.substring(6, 11));
        System.out.println(s.indexOf("GGava"));
        System.out.println(s.replace("World", "Rust"));
        System.out.println(s.split(" ")[1]);
        StringBuilder sb = new StringBuilder();
        sb.append("x=").append(42).append(",y=").append(7L).append(",z=").append(true);
        System.out.println(sb.toString());
        System.out.println(String.format("%d-%s-%.2f", 5, "mid", 2.5));
        System.out.println("ab".repeat(3));
        System.out.println("  pad  ".strip());
        System.out.println(String.valueOf(3.5d));
        System.out.println(s.compareTo("Hello GGava World") == 0);
        System.out.println(s.charAt(6));
        System.out.println("abc".equalsIgnoreCase("ABC"));
        System.out.println(s.startsWith("Hello"));
        System.out.println(s.endsWith("World"));
        System.out.println(String.join("-", "a", "b", "c"));
        System.out.println(new String(new char[]{'g','g'}));
    }
}
'''

TESTS["LamT"] = r'''
import java.util.function.*;
import java.util.*;
public class LamT {
    public static void main(String[] a) {
        Supplier<String> sup = () -> "sup";
        Function<Integer, Integer> sq = x -> x * x;
        BiFunction<Integer, Integer, Integer> add = (x, y) -> x + y;
        System.out.println(sup.get());
        System.out.println(sq.apply(9));
        System.out.println(add.apply(3, 4));
        Runnable r = () -> System.out.println("ran");
        r.run();
        Function<String, Integer> len = String::length;
        System.out.println(len.apply("lambda"));
        List<Integer> xs = new ArrayList<>(List.of(5, 1, 3));
        xs.sort((x, y) -> x - y);
        System.out.println(xs);
        List<String> up = new ArrayList<>();
        for (String w : List.of("aa", "bb")) up.add(w.toUpperCase());
        System.out.println(up);
        IntUnaryOperator fact = null;
        System.out.println(((Supplier<Integer>) () -> 10).get());
    }
}
'''

TESTS["RecT"] = r'''
public class RecT {
    record Point(int x, int y) {}
    record Pair(String k, Integer v) {}
    public static void main(String[] a) {
        Point p = new Point(1, 2);
        Point q = new Point(1, 2);
        System.out.println(p);
        System.out.println(p.x() + "," + p.y());
        System.out.println(p.equals(q));
        System.out.println(p.hashCode() == q.hashCode());
        System.out.println(new Pair("k", 7));
        System.out.println(p.equals(new Point(9, 9)));
    }
}
'''

TESTS["ArfuT"] = r'''
import java.util.concurrent.atomic.*;
public class ArfuT {
    static class Box { volatile int i; volatile String s; }
    public static void main(String[] a) {
        AtomicInteger ai = new AtomicInteger(5);
        System.out.println(ai.incrementAndGet());
        System.out.println(ai.compareAndSet(6, 60));
        System.out.println(ai.get());
        System.out.println(ai.getAndAdd(10));
        AtomicBoolean ab = new AtomicBoolean(true);
        System.out.println(ab.compareAndSet(true, false));
        System.out.println(ab.get());
        AtomicLong al = new AtomicLong(1L << 33);
        System.out.println(al.incrementAndGet());
        AtomicReference<String> ar = new AtomicReference<>("x");
        System.out.println(ar.getAndSet("y"));
        System.out.println(ar.get());
        AtomicIntegerFieldUpdater<Box> up = AtomicIntegerFieldUpdater.newUpdater(Box.class, "i");
        Box b = new Box();
        System.out.println(up.incrementAndGet(b));
        AtomicReferenceFieldUpdater<Box, String> us = AtomicReferenceFieldUpdater.newUpdater(Box.class, String.class, "s");
        System.out.println(us.compareAndSet(b, null, "set"));
        System.out.println(b.s);
    }
}
'''

TESTS["VarHT"] = r'''
import java.lang.invoke.*;
public class VarHT {
    int inst = 5;
    static int stat = 7;
    public static void main(String[] a) throws Throwable {
        VarHT o = new VarHT();
        MethodHandles.Lookup l = MethodHandles.lookup();
        VarHandle vh = l.findVarHandle(VarHT.class, "inst", int.class);
        System.out.println(vh.get(o));
        vh.set(o, 9);
        System.out.println(o.inst);
        System.out.println(vh.compareAndSet(o, 9, 11));
        System.out.println(o.inst);
        System.out.println(vh.getAndAdd(o, 4));
        System.out.println(o.inst);
        System.out.println(stat);
    }
}
'''

TESTS["MhT"] = r'''
import java.lang.invoke.*;
public class MhT {
    public static int twice(int x) { return x * 2; }
    public int addOne(int x) { return x + 1; }
    public static void main(String[] a) throws Throwable {
        MethodHandles.Lookup l = MethodHandles.lookup();
        MethodHandle st = l.findStatic(MhT.class, "twice", MethodType.methodType(int.class, int.class));
        System.out.println(st.invoke(21));
        MethodHandle vt = l.findVirtual(MhT.class, "addOne", MethodType.methodType(int.class, int.class));
        System.out.println(vt.invoke(new MhT(), 41));
        System.out.println(st.type());
        MethodHandle ins = MethodHandles.insertArguments(vt, 1, 100);
        System.out.println(ins.invoke(new MhT()));
    }
}
'''

TESTS["SharT"] = r'''
import io.netty.channel.ChannelHandler;
public class SharT {
    @ChannelHandler.Sharable
    static class Sh {}
    static class NoSh {}
    public static void main(String[] a) {
        System.out.println(Sh.class.isAnnotationPresent(ChannelHandler.Sharable.class));
        System.out.println(NoSh.class.isAnnotationPresent(ChannelHandler.Sharable.class));
        System.out.println(ChannelHandler.Sharable.class.isAnnotation());
        System.out.println(new Sh().toString().startsWith("SharT$"));
    }
}
'''

TESTS["NettyT5"] = r'''
import io.netty.buffer.*;
public class NettyT5 {
    public static void main(String[] a) {
        ByteBuf b = Unpooled.buffer();
        b.writeInt(0x12345678);
        b.writeByte(0xAB);
        b.writeLong(1L);
        System.out.println(Integer.toHexString(b.readInt()));
        System.out.println(b.readByte());
        System.out.println(b.readLong());
        System.out.println(b.readerIndex());
        System.out.println(b.writerIndex());
        ByteBuf c = b.copy();
        System.out.println(c.capacity());
        b.resetReaderIndex();
        System.out.println(Integer.toHexString(b.readInt()));
        UnpooledHeapByteBuf h = new UnpooledHeapByteBuf(UnpooledByteBufAllocator.DEFAULT, 4, 64);
        h.writeInt(77);
        System.out.println(h.readInt());
    }
}
'''

TESTS["NettyT3"] = r'''
import io.netty.buffer.*;
public class NettyT3 {
    public static void main(String[] a) {
        // Only APIs present in both runtimes' netty slices (the mc-classes
        // slice omits channel classes HotSpot would NCDFE on).
        ByteBuf w = Unpooled.wrappedBuffer(new byte[]{1, 2, 3, 4, 5});
        System.out.println(w.readByte());
        ByteBuf s = w.slice(1, 3);
        System.out.println(s.readByte() + s.readByte() + s.readByte());
        System.out.println(w.isReadable());
        w.clear();
        System.out.println(w.isReadable());
        ByteBuf d = Unpooled.copiedBuffer("nettyggava".getBytes());
        System.out.println(d.readableBytes());
        byte[] arr = new byte[5];
        d.readBytes(arr);
        System.out.println(new String(arr));
        System.out.println(io.netty.channel.ChannelHandler.Sharable.class.getCanonicalName());
    }
}
'''

TESTS["TlrT"] = r'''
import java.util.*;
public class TlrT {
    static final ThreadLocal<Integer> TL = new ThreadLocal<>();
    static final ThreadLocal<String> WI = ThreadLocal.withInitial(() -> "init");
    public static void main(String[] a) {
        TL.set(42);
        System.out.println(TL.get());
        System.out.println(WI.get());
        WI.set("next");
        System.out.println(WI.get());
        TL.remove();
        System.out.println(TL.get());
        WI.remove();
        System.out.println(WI.get());
        System.out.println(TLRHelper.check());
    }
}
class TLRHelper {
    static String check() {
        ThreadLocal<int[]> tl = new ThreadLocal<>();
        tl.set(new int[]{1, 2, 3});
        int[] v = tl.get();
        return v[0] + "" + v[2] + v.length;
    }
}
'''

TESTS["ConvT"] = r'''
public class ConvT {
    public static void main(String[] a) {
        System.out.println(Integer.parseInt("-42"));
        System.out.println(Integer.parseInt("ff", 16));
        System.out.println(Integer.valueOf("17"));
        System.out.println(Long.parseLong("123456789012"));
        System.out.println(Double.parseDouble("3.25"));
        System.out.println(Integer.toString(255, 16));
        System.out.println(Integer.toBinaryString(10));
        System.out.println(Integer.toOctalString(8));
        System.out.println(Integer.toHexString(48879));
        System.out.println(Integer.bitCount(0b1011));
        System.out.println(Integer.reverse(1));
        System.out.println(Integer.rotateLeft(1, 4));
        System.out.println(Integer.highestOneBit(100));
        System.out.println(Integer.decode("0x1f"));
        System.out.println(Character.digit('a', 16));
        System.out.println(Integer.MAX_VALUE);
        System.out.println(Long.MAX_VALUE);
    }
}
'''

TESTS["ExT"] = r'''
public class ExT {
    static class MyEx extends RuntimeException {
        MyEx(String m, Throwable c) { super(m, c); }
    }
    public static void main(String[] a) {
        try {
            throw new MyEx("boom", new IllegalArgumentException("bad"));
        } catch (MyEx e) {
            System.out.println(e.getMessage());
            System.out.println(e.getCause().getMessage());
            System.out.println(e.getStackTrace().length > 0);
            System.out.println(e.getClass().getName());
        }
        try {
            Integer.parseInt("zz");
        } catch (NumberFormatException e) {
            System.out.println("NFE");
        }
        try {
            throw new IllegalStateException("two");
        } catch (IllegalStateException | NullPointerException e) {
            System.out.println("multi: " + e.getMessage());
        } finally {
            System.out.println("finally");
        }
    }
}
'''

TESTS["ColT"] = r'''
import java.util.*;
public class ColT {
    public static void main(String[] a) {
        List<Integer> al = new ArrayList<>();
        al.add(3); al.add(1); al.add(2);
        Collections.sort(al);
        System.out.println(al);
        Collections.reverse(al);
        System.out.println(al);
        System.out.println(al.contains(1));
        System.out.println(al.remove(Integer.valueOf(1)));
        System.out.println(al.size());
        LinkedList<String> ll = new LinkedList<>();
        ll.addFirst("f"); ll.addLast("l");
        System.out.println(ll.getFirst() + ll.getLast());
        ArrayDeque<Integer> dq = new ArrayDeque<>();
        dq.push(1); dq.push(2);
        System.out.println(dq.pop());
        TreeSet<Integer> ts = new TreeSet<>(List.of(5, 1, 3));
        System.out.println(ts.first() + "/" + ts.last());
        TreeMap<String, Integer> tm = new TreeMap<>();
        tm.put("b", 2); tm.put("a", 1);
        System.out.println(tm.firstKey());
        System.out.println(tm.get("b"));
        List<String> im = List.of("x", "y");
        System.out.println(im.get(1) + im.size());
        Set<Integer> hs = new HashSet<>(List.of(1, 2, 2, 3));
        System.out.println(hs.size());
    }
}
'''

TESTS["CfT"] = r'''
import java.lang.annotation.*;
@Retention(RetentionPolicy.RUNTIME)
@interface Marker { int id(); String name(); }
@Marker(id = 7, name = "seven")
public class CfT {
    public static void main(String[] a) {
        Marker m = CfT.class.getAnnotation(Marker.class);
        System.out.println(m.id() + "/" + m.name());
        System.out.println(CfT.class.isAnnotationPresent(Marker.class) + " " + String.class.getAnnotation(Marker.class));
        System.out.println(m.annotationType().getSimpleName());
    }
}
'''

TESTS["ChT"] = r'''
public class ChT {
    public static void main(String[] a) {
        System.out.println(Character.isDigit('5'));
        System.out.println(Character.isLetter('x'));
        System.out.println(Character.toUpperCase('q'));
        System.out.println(Character.toLowerCase('Q'));
        System.out.println(Character.getNumericValue('9'));
        System.out.println(Character.isWhitespace(' '));
        System.out.println(Character.isAlphabetic('_'));
        System.out.println(Character.toString('z'));
        System.out.println((int) Character.MAX_VALUE);
        System.out.println(Character.isUpperCase('A'));
    }
}
'''

TESTS["IoT"] = r'''
import java.io.*;
import java.nio.file.*;
import java.util.Arrays;
public class IoT {
    public static void main(String[] a) throws Exception {
        byte[] data = "ggava-io-test-123".getBytes("UTF-8");
        Path p = Paths.get("/tmp/ggava_iot.txt");
        Files.write(p, data);
        byte[] back = Files.readAllBytes(p);
        System.out.println(Arrays.equals(data, back));
        System.out.println(back.length);
        ByteArrayInputStream bin = new ByteArrayInputStream(data);
        ByteArrayOutputStream bout = new ByteArrayOutputStream();
        int c;
        while ((c = bin.read()) != -1) bout.write(c);
        System.out.println(new String(bout.toByteArray(), "UTF-8"));
        bin.reset();
        System.out.println(bin.available());
        BufferedReader br = new BufferedReader(new StringReader("l1\nl2"));
        System.out.println(br.readLine());
        System.out.println(br.readLine());
    }
}
'''

TESTS["ThT"] = r'''
import java.util.concurrent.atomic.*;
public class ThT {
    static final AtomicInteger SUM = new AtomicInteger(0);
    public static void main(String[] a) throws Exception {
        Thread t1 = new Thread(() -> { for (int i = 0; i < 100; i++) SUM.incrementAndGet(); });
        Thread t2 = new Thread(() -> { for (int i = 0; i < 100; i++) SUM.addAndGet(2); });
        t1.start(); t2.start();
        t1.join(); t2.join();
        System.out.println(SUM.get());
        Thread cur = Thread.currentThread();
        System.out.println(cur.getName().length() > 0);
        System.out.println(Thread.currentThread().getStackTrace().length > 0);
        Thread.sleep(1);
        System.out.println("sleep-ok");
        Object lock = new Object();
        synchronized (lock) { System.out.println("sync-ok"); }
    }
}
'''

TESTS["RegT"] = r'''
import java.util.regex.*;
public class RegT {
    public static void main(String[] a) {
        Pattern p = Pattern.compile("a+b");
        Matcher m = p.matcher("xaaabyz");
        System.out.println(m.find());
        System.out.println(m.group());
        System.out.println("123abc".matches("[0-9]+[a-z]+"));
        System.out.println(String.join("|", "a1b2".split("[0-9]")));
        System.out.println("aXbXc".replaceAll("X", "-"));
        Pattern q = Pattern.compile(Pattern.quote("a.b"));
        System.out.println(q.matcher("a.b").matches());
        System.out.println(q.matcher("axb").matches());
        Pattern g = Pattern.compile("([a-z]+)([0-9]+)");
        Matcher gm = g.matcher("run42");
        gm.find();
        System.out.println(gm.group(1) + "/" + gm.group(2));
    }
}
'''

TESTS["MAnnT"] = r'''
import java.lang.annotation.*;
@Retention(RetentionPolicy.RUNTIME)
@interface Mk {}
public class MAnnT {
    @Mk void m1() {}
    void m2() {}
    public static void main(String[] a) throws Exception {
        System.out.println("m1=" + MAnnT.class.getDeclaredMethod("m1").getAnnotation(Mk.class));
        System.out.println("m2=" + MAnnT.class.getDeclaredMethod("m2").getAnnotation(Mk.class));
        System.out.println(MAnnT.class.getDeclaredMethod("m1").isAnnotationPresent(Mk.class));
    }
}
'''

n = 0
for name, body in TESTS.items():
    with open(f"{D}/{name}.java", "w") as f:
        f.write(body.lstrip())
    n += 1
print(f"wrote {n} test sources to {D}")
