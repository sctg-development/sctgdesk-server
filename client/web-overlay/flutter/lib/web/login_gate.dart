import 'dart:async';
import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:flutter_hbb/common/widgets/login.dart';
import 'package:flutter_hbb/mobile/pages/home_page.dart';
import 'package:flutter_hbb/models/user_model.dart';
import 'package:flutter_hbb/utils/http_service.dart' as http;
import 'package:get/get.dart';

import '../common.dart';
import '../models/platform_model.dart';

/// The home of the web client. When hbbs runs with --logged-in-only it refuses every connection of a signed-out
/// user, so the page shows only the login until there is a session. This is for the user: hbbs is what enforces it.
class WebLoginGate extends StatefulWidget {
  const WebLoginGate({Key? key}) : super(key: key);

  /// `login_required` of `GET /api/webclient`. False when the server does not say (older than this field) or does
  /// not answer: the page is then the one without the gate.
  static bool loginRequired = false;

  @override
  State<WebLoginGate> createState() => _WebLoginGateState();
}

class _WebLoginGateState extends State<WebLoginGate> {
  static const _startTimeout = Duration(seconds: 5);

  bool _starting = true;
  bool _signedIn = false;
  bool _dialogOpen = false;
  Timer? _sessionTimer;

  /// The name alone is not a session: the client also sets it when the server asks for a verification code.
  bool get _hasSession =>
      gFFI.userModel.isLogin &&
      bind.mainGetLocalOption(key: 'access_token').isNotEmpty;

  @override
  void initState() {
    super.initState();
    _start();
  }

  @override
  void dispose() {
    _sessionTimer?.cancel();
    super.dispose();
  }

  Future<void> _start() async {
    final deadline = DateTime.now().add(_startTimeout);
    WebLoginGate.loginRequired = await _queryLoginRequired();
    if (WebLoginGate.loginRequired) {
      // main() is checking the stored token: an expired one must not show the home page first
      while (refreshingUser && DateTime.now().isBefore(deadline)) {
        await Future.delayed(const Duration(milliseconds: 50));
      }
    }
    if (!mounted) return;
    setState(() {
      _starting = false;
      _signedIn = _hasSession;
    });
    if (!WebLoginGate.loginRequired) return;
    if (!_signedIn) _login();
    // The token is a plain local option, written by several login paths: there is nothing to listen to
    _sessionTimer = Timer.periodic(const Duration(milliseconds: 200), (_) {
      if (_hasSession == _signedIn) return;
      setState(() => _signedIn = !_signedIn);
      if (!_signedIn) _login();
    });
  }

  static Future<bool> _queryLoginRequired() async {
    try {
      final url = await bind.mainGetApiServer();
      final resp = await http
          .get(Uri.parse('$url/api/webclient'))
          .timeout(_startTimeout);
      return jsonDecode(resp.body)['login_required'] == true;
    } catch (e) {
      debugPrint('login_required is unknown: $e');
      return false;
    }
  }

  void _login() {
    WidgetsBinding.instance.addPostFrameCallback((_) async {
      if (!mounted || _dialogOpen || _hasSession) return;
      _dialogOpen = true;
      try {
        await loginDialog();
      } finally {
        _dialogOpen = false;
      }
    });
    WidgetsBinding.instance.scheduleFrame();
  }

  @override
  Widget build(BuildContext context) {
    if (!_starting && (_signedIn || !WebLoginGate.loginRequired)) {
      return WebHomePage();
    }
    return Scaffold(
      appBar: AppBar(
        centerTitle: true,
        title: Text(bind.mainGetAppNameSync()),
      ),
      body: Center(
        child: _starting
            ? const CircularProgressIndicator()
            : ElevatedButton(
                onPressed: _login,
                child: Text(translate('Login')),
              ),
      ),
    );
  }
}
