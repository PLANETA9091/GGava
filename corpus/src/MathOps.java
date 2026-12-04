public class MathOps {
    public static void main(String[] args) {
        System.out.println(Math.abs(-5));
        System.out.println(Math.abs(-5.5));
        System.out.println(Math.abs(5));
        System.out.println(Math.max(3, 7));
        System.out.println(Math.min(3.5, 7.5));
        System.out.println(Math.sqrt(16.0));
        System.out.println(Math.sqrt(2.0));
        System.out.println(Math.pow(2, 10));
        System.out.println(Math.pow(2.0, 0.5));
        System.out.println(Math.floor(3.7));
        System.out.println(Math.floor(-3.7));
        System.out.println(Math.ceil(3.2));
        System.out.println(Math.ceil(-3.2));
        System.out.println(Math.round(3.5));
        System.out.println(Math.round(3.4));
        System.out.println(Math.round(-3.5));
        System.out.println(Math.round(2.5f));
        System.out.println(Math.abs(Integer.MIN_VALUE));
        System.out.println(Math.floorDiv(-7, 2));
        System.out.println(Math.floorMod(-7, 2));
        System.out.println(Math.floorDiv(7, -2));
        System.out.println(Math.floorMod(7, -2));
        try { Math.floorDiv(1, 0); } catch (ArithmeticException e) { System.out.println("fdiv0"); }
        System.out.println(Math.signum(-3.5));
        System.out.println(Math.signum(3.5));
        System.out.println(Math.signum(0.0));
        System.out.println(Math.hypot(3, 4));
        System.out.println(Math.cbrt(27.0));
        System.out.println(Math.exp(0.0));
        System.out.println(Math.log(1.0));
        System.out.println(Math.log10(100.0));
        System.out.println(Math.toRadians(180.0));
        System.out.println(Math.rint(2.5));
        System.out.println(Math.rint(3.5));
        try { System.out.println(Math.addExact(Integer.MAX_VALUE, 1)); } catch (ArithmeticException e) { System.out.println("addExact"); }
        System.out.println(Math.addExact(2, 3));
        try { System.out.println(Math.multiplyExact(Integer.MAX_VALUE, 2)); } catch (ArithmeticException e) { System.out.println("mulExact"); }
        System.out.println(Math.toIntExact(5L));
        try { Math.toIntExact(Integer.MAX_VALUE + 1L); } catch (ArithmeticException e) { System.out.println("toIntExact"); }
        System.out.println(Math.min(1.0, Double.NaN));
        System.out.println(Math.max(1.0, Double.NaN));
        System.out.println(Math.abs(-0.0));
        System.out.println(1.0 / Math.abs(-0.0));
    }
}
