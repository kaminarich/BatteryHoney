package battery.honey.a

object a {
    init {
        System.loadLibrary("bhguard")
    }

    @JvmStatic
    external fun a(p0: String, p1: String): Int

    @JvmStatic
    external fun b(p0: String, p1: String, p2: Int, p3: String): String?

    @JvmStatic
    external fun c(p0: String, p1: String, p2: String, p3: Int): String?

    @JvmStatic
    external fun d(p0: String, p1: ByteArray, p2: Int): ByteArray?

    @JvmStatic
    external fun e(p0: Int, p1: String): String?
}
