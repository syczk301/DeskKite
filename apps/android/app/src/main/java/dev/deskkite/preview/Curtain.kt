package dev.deskkite.preview

import androidx.compose.foundation.layout.padding
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay
import org.json.JSONObject

internal enum class CurtainPhase(val note: String, val timeout: Long = 0L) {
    Ready("需在 Windows 被控电脑上确认"),
    Waiting("等待对方同意，请暂停操作", 55000L),
    Confirm("等待本机快捷键确认，远端键鼠暂时停用", 20000L),
    Active("对方已确认开启防窥，最长 10 分钟", 605000L),
    Cancelling("正在撤回或退出防窥…", 8000L),
    Closed("防窥请求已结束"),
    Denied("对方未同意或请求已过期"),
    Failed("未能开启防窥，请在被控电脑上检查"),
    Unknown("未收到最新状态，请在被控电脑上核对");

    val action: String? get() = when (this) {
        Waiting, Confirm, Active, Unknown -> "cancel"
        Cancelling -> null
        else -> "request"
    }

    fun received(state: String): CurtainPhase {
        if (action == "request") return this
        return when (state) {
            "confirm" -> if (this == Waiting) Confirm else this
            "active" -> if (this == Waiting || this == Confirm) Active else this
            "closed" -> Closed
            "denied" -> Denied
            "failed" -> Failed
            else -> this
        }
    }
}

internal fun curtainSupported(peer: JSONObject) =
    peer.optString("platform").equals("Windows", ignoreCase = true) &&
        runCatching { JSONObject(peer.optString("platform_additions")).opt("deskkite_curtain") == 1 }
            .getOrDefault(false)

@Composable
internal fun CurtainChoice(phase: CurtainPhase, choose: (String) -> Unit) {
    val caption = when (phase) {
        CurtainPhase.Waiting, CurtainPhase.Confirm -> "撤回防窥请求"
        CurtainPhase.Active -> "退出远端防窥"
        CurtainPhase.Unknown -> "请求退出防窥"
        else -> "请求远端防窥"
    }
    phase.action?.let { op -> DropdownMenuItem({ Text(caption) }, { choose(op) }) }
    Text(phase.note, Modifier.padding(start=16.dp, end=16.dp, bottom=8.dp),
        style = MaterialTheme.typography.bodySmall)
}

@Composable
internal fun CurtainTimeout(phase: CurtainPhase, expire: () -> Unit) {
    LaunchedEffect(phase) {
        if (phase.timeout > 0L) {
            delay(phase.timeout)
            expire()
        }
    }
}
