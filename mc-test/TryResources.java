public class TryResources {
    static class Res implements AutoCloseable {
        final String name;
        static final java.util.List<String> log = new java.util.ArrayList<>();
        Res(String n) {
            name = n;
            log.add("open " + n);
        }
        public void close() {
            log.add("close " + name);
        }
    }

    static class Failing extends Res {
        Failing(String n) { super(n); }
        public void close() {
            log.add("close-fail " + name);
            throw new IllegalStateException("close blew up: " + name);
        }
    }

    public static void main(String[] args) {
        try (Res r1 = new Res("one"); Res r2 = new Res("two")) {
            Res.log.add("body");
        }
        System.out.println(Res.log);

        Res.log.clear();
        try (Failing f = new Failing("boom")) {
            Res.log.add("failing body");
        } catch (IllegalStateException e) {
            System.out.println(e.getMessage());
        }
        System.out.println(Res.log);

        // suppressed: body throws AND close throws
        Res.log.clear();
        try (Failing f = new Failing("trap")) {
            throw new IllegalStateException("body blew up");
        } catch (IllegalStateException e) {
            System.out.println("primary: " + e.getMessage());
            Throwable[] sup = e.getSuppressed();
            System.out.println("suppressed=" + sup.length);
        }
        System.out.println(Res.log);

        // try-with-return
        Res.log.clear();
        System.out.println(withReturn());
        System.out.println(Res.log);
    }

    static String withReturn() {
        try (Res r = new Res("ret")) {
            return "from-try";
        }
    }
}
