public class Format25 {
    public static void main(String[] args) {
        System.out.println(String.format("%d-%s-%d", 42, "ggava", -7));
        System.out.println(String.format("%05d|%-6s|%+d", 42, "ok", 9));
        System.out.println(String.format("%x %X %o %b", 255, 255, 8, true));
        System.out.println(String.format("%c%c", 'G', 'V'));
        System.out.println(String.format("%.2f %e", 3.14159, 12345.678));
        System.out.printf("printf %s = %d%%%n", "answer", 99);
        System.out.println(String.format("%,d", 1234567));
    }
}
