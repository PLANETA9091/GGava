public class Clr {
    public static void main(String[] a) throws Exception {
        Class<?> c = Class.forName("sun.util.cldr.CLDRLocaleProviderAdapter");
        Object o = c.getDeclaredConstructor().newInstance();
        System.out.println("adapter=" + o.getClass().getName());
        System.out.println("done");
    }
}
