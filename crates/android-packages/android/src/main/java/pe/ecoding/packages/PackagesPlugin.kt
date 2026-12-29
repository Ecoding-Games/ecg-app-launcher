package pe.ecoding.packages

import android.app.Activity
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.IntentSender
import android.content.pm.PackageInstaller
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.provider.Settings
import androidx.activity.result.ActivityResult
import androidx.core.content.ContextCompat
import androidx.core.content.pm.PackageInfoCompat
import app.tauri.annotation.ActivityCallback
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import java.io.File
import java.util.concurrent.atomic.AtomicInteger
import kotlin.concurrent.thread

@InvokeArg
class Target {
    lateinit var packageName: String
    var path: String? = null
}

/** Tiempo que se espera al instalador propio del teléfono antes de dar algo por cancelado. */
private const val GRACE_MS = 3000L

@TauriPlugin
class PackagesPlugin(private val activity: Activity) : Plugin(activity) {
    private val requests = AtomicInteger()
    private val main = Handler(Looper.getMainLooper())
    private var resumed = true

    override fun onPause() {
        resumed = false
    }

    override fun onResume() {
        resumed = true
    }

    @Command
    fun version(invoke: Invoke) {
        val name = invoke.parseArgs(Target::class.java).packageName
        val version = try {
            activity.packageManager.getPackageInfo(name, 0).versionName ?: ""
        } catch (_: PackageManager.NameNotFoundException) {
            null
        }
        invoke.resolve(JSObject().apply { if (version != null) put("version", version) })
    }

    @Command
    fun launch(invoke: Invoke) {
        val name = invoke.parseArgs(Target::class.java).packageName
        val intent = activity.packageManager.getLaunchIntentForPackage(name)
            ?: return invoke.reject("El juego no está instalado")
        activity.startActivity(intent)
        invoke.resolve()
    }

    /**
     * Pide permitir que eGames instale aplicaciones, si falta. Se hace antes de descargar y no en
     * medio de la instalación: al volver de Ajustes, Android 14 la da por cancelada.
     */
    @Command
    fun allowInstalls(invoke: Invoke) {
        if (canInstall()) return invoke.resolve()
        val settings = Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:${activity.packageName}"))
        startActivityForResult(invoke, settings, "installsAllowed")
    }

    @ActivityCallback
    fun installsAllowed(invoke: Invoke, @Suppress("UNUSED_PARAMETER") result: ActivityResult) {
        // El resultado de Ajustes no es confiable: se mira el permiso.
        if (canInstall()) invoke.resolve() else invoke.reject("Para instalar juegos, permite que eGames instale aplicaciones")
    }

    /** Antes de Android 8 el permiso era general y lo pide el propio instalador. */
    private fun canInstall() =
        Build.VERSION.SDK_INT < Build.VERSION_CODES.O || activity.packageManager.canRequestPackageInstalls()

    @Command
    fun install(invoke: Invoke) {
        val args = invoke.parseArgs(Target::class.java)
        val apk = File(args.path ?: return invoke.reject("Falta el archivo del juego"))
        install(Install(invoke, args.packageName, apk), ask = false)
    }

    private inner class Install(val invoke: Invoke, val name: String, val apk: File) {
        private val before = info()?.lastUpdateTime
        @Suppress("DEPRECATION")
        private val expected = activity.packageManager.getPackageArchiveInfo(apk.path, 0)
            ?.let(PackageInfoCompat::getLongVersionCode)

        private fun info() = runCatching { activity.packageManager.getPackageInfo(name, 0) }.getOrNull()

        fun done() = info()?.let {
            it.lastUpdateTime != before && PackageInfoCompat.getLongVersionCode(it) == expected
        } ?: false
    }

    private fun install(request: Install, ask: Boolean) {
        val invoke = request.invoke
        // Copiar el APK tarda: no puede ocupar el hilo de la interfaz.
        thread {
            val installer = activity.packageManager.packageInstaller
            var id: Int? = null
            try {
                val params = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL)
                // El sistema rechaza el APK si es de otro paquete.
                params.setAppPackageName(request.name)
                params.setSize(request.apk.length())
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                    // Solo se cumple al actualizar juegos que instaló eGames; si no, pregunta.
                    params.setRequireUserAction(
                        if (ask) PackageInstaller.SessionParams.USER_ACTION_REQUIRED
                        else PackageInstaller.SessionParams.USER_ACTION_NOT_REQUIRED
                    )
                }
                val session = installer.createSession(params).also { id = it }
                installer.openSession(session).use { open ->
                    open.openWrite("base.apk", 0, request.apk.length()).use { out ->
                        request.apk.inputStream().use { it.copyTo(out, 1 shl 16) }
                        open.fsync(out)
                    }
                    open.commit(resultSender { status, detail, asked ->
                        val rejected = status == PackageInstaller.STATUS_FAILURE_ABORTED ||
                            status == PackageInstaller.STATUS_FAILURE
                        when {
                            status == PackageInstaller.STATUS_SUCCESS -> invoke.resolve()
                            rejected -> verify(request, asked, ask) { invoke.reject(explain(status, detail)) }
                            else -> invoke.reject(explain(status, detail))
                        }
                    })
                }
            } catch (e: Exception) {
                id?.let { runCatching { installer.abandonSession(it) } }
                invoke.reject("No se pudo instalar: ${e.message}")
            }
        }
    }

    /**
     * Algunas marcas cancelan la sesión y siguen con su propio instalador, así que un rechazo no
     * prueba que se canceló: se espera a que el jugador vuelva y se mira qué versión quedó. Otras
     * rechazan las actualizaciones sin preguntas: ahí se repite pidiendo la confirmación.
     */
    private fun verify(request: Install, asked: Boolean, retried: Boolean, reject: () -> Unit) {
        var left = !resumed
        var since = SystemClock.elapsedRealtime()
        val check = object : Runnable {
            override fun run() {
                val now = SystemClock.elapsedRealtime()
                if (!resumed) {
                    left = true
                    since = now
                }
                when {
                    request.done() -> request.invoke.resolve()
                    now - since < GRACE_MS -> main.postDelayed(this, 250)
                    !left && !asked && !retried && Build.VERSION.SDK_INT >= Build.VERSION_CODES.S ->
                        install(request, ask = true)
                    else -> reject()
                }
            }
        }
        main.post(check)
    }

    @Command
    fun uninstall(invoke: Invoke) {
        val name = invoke.parseArgs(Target::class.java).packageName
        activity.packageManager.packageInstaller.uninstall(name, resultSender { status, detail, _ ->
            if (status == PackageInstaller.STATUS_SUCCESS) invoke.resolve() else invoke.reject(explain(status, detail))
        })
    }

    /** Recibe el resultado del sistema y, si hace falta, muestra su pantalla de confirmación. */
    private fun resultSender(onResult: (status: Int, detail: String?, asked: Boolean) -> Unit): IntentSender {
        val request = requests.incrementAndGet()
        val action = "${activity.packageName}.PACKAGE_RESULT.$request"
        val receiver = object : BroadcastReceiver() {
            private var asked = false

            override fun onReceive(context: Context, intent: Intent) {
                val status = intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)
                if (status == PackageInstaller.STATUS_PENDING_USER_ACTION) {
                    @Suppress("DEPRECATION")
                    val confirm = intent.getParcelableExtra<Intent>(Intent.EXTRA_INTENT)
                    if (confirm != null) {
                        asked = true
                        return activity.startActivity(confirm)
                    }
                }
                context.unregisterReceiver(this)
                onResult(status, intent.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE), asked)
            }
        }
        val app = activity.applicationContext
        ContextCompat.registerReceiver(app, receiver, IntentFilter(action), ContextCompat.RECEIVER_NOT_EXPORTED)
        // Mutable porque el sistema agrega el resultado; dirigido solo a eGames.
        val mutable = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) PendingIntent.FLAG_MUTABLE else 0
        val intent = Intent(action).setPackage(activity.packageName)
        return PendingIntent.getBroadcast(app, request, intent, mutable or PendingIntent.FLAG_UPDATE_CURRENT).intentSender
    }

    private fun explain(status: Int, detail: String?) = when (status) {
        PackageInstaller.STATUS_FAILURE_ABORTED -> "Cancelaste la operación"
        PackageInstaller.STATUS_FAILURE_BLOCKED -> "El teléfono bloqueó la instalación"
        PackageInstaller.STATUS_FAILURE_STORAGE -> "No hay espacio suficiente en el teléfono"
        PackageInstaller.STATUS_FAILURE_INCOMPATIBLE -> "Este juego no es compatible con tu teléfono"
        PackageInstaller.STATUS_FAILURE_CONFLICT ->
            "Ya tienes una copia del juego que no viene de eGames. Desinstálala primero; se borrarán sus partidas"
        else -> "Android no pudo completar la operación" + (detail?.let { ": $it" } ?: "")
    }
}
