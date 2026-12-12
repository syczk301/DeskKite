package dev.deskkite.preview

import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.input.key.onPreviewKeyEvent
import android.view.KeyEvent
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation

// Hold focus through the whole physical keystroke. Releasing Enter after a focus
// change can otherwise activate the newly focused settings button.
@Composable
private fun Modifier.accountEnter(advance: () -> Unit): Modifier {
    var pressed by remember { mutableStateOf<Int?>(null) }
    return onFocusChanged { if (!it.hasFocus) pressed = null }.onPreviewKeyEvent { event ->
        val key = event.nativeKeyEvent
        if (key.keyCode != KeyEvent.KEYCODE_ENTER && key.keyCode != KeyEvent.KEYCODE_NUMPAD_ENTER)
            return@onPreviewKeyEvent false
        when (key.action) {
            KeyEvent.ACTION_DOWN -> {
                if (key.repeatCount == 0) pressed = key.keyCode
                true
            }
            KeyEvent.ACTION_UP -> {
                val activate = pressed == key.keyCode && !key.isCanceled
                pressed = null
                if (activate) advance()
                true
            }
            else -> false
        }
    }
}

@Composable
internal fun AccountForm(
    user: String,
    changeUser: (String) -> Unit,
    registering: Boolean,
    switchMode: () -> Unit,
    busy: Boolean,
    submit: (password: String, invite: String) -> Unit,
) {
    var password by remember { mutableStateOf("") }
    var invite by remember(registering) { mutableStateOf("") }
    val passwordFocus = remember { FocusRequester() }
    val inviteFocus = remember { FocusRequester() }
    val focus = LocalFocusManager.current
    fun canSubmit() = !busy && user.isNotBlank() && password.isNotEmpty() && (!registering || invite.isNotBlank())

    fun finish() {
        if (!canSubmit()) return
        focus.clearFocus()
        submit(password, if (registering) invite else "")
        password = ""
        invite = ""
    }

    OutlinedTextField(user, changeUser, Modifier.fillMaxWidth().accountEnter { passwordFocus.requestFocus() }, enabled = !busy,
        label = { Text("账号") }, singleLine = true,
        keyboardOptions = KeyboardOptions(autoCorrectEnabled = false, imeAction = ImeAction.Next),
        keyboardActions = KeyboardActions(onNext = { passwordFocus.requestFocus() }))
    OutlinedTextField(password, { password = it }, Modifier.fillMaxWidth().focusRequester(passwordFocus).accountEnter {
            if (registering) inviteFocus.requestFocus() else finish()
        },
        enabled = !busy, label = { Text("密码") }, singleLine = true,
        visualTransformation = PasswordVisualTransformation(),
        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password,
            imeAction = if (registering) ImeAction.Next else ImeAction.Done),
        keyboardActions = KeyboardActions(onNext = { if (registering) inviteFocus.requestFocus() }, onDone = { finish() }))
    if (registering) {
        OutlinedTextField(invite, { invite = it }, Modifier.fillMaxWidth().focusRequester(inviteFocus).accountEnter(::finish),
            enabled = !busy, label = { Text("邀请码") }, singleLine = true,
            visualTransformation = PasswordVisualTransformation(),
            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password, imeAction = ImeAction.Done),
            keyboardActions = KeyboardActions(onDone = { finish() }))
    }
    Button(::finish, Modifier.fillMaxWidth(), enabled = canSubmit()) { Text(if (registering) "注册并登录" else "登录") }
    TextButton(onClick = switchMode, enabled = !busy) { Text(if (registering) "返回登录" else "使用邀请码注册") }
}
