@echo off
rem Run as administrator. Allows XR Hub to reach the agent (TCP 8765) from the private (home) network only.
netsh advfirewall firewall delete rule name="XR Hub agent" >nul 2>&1
netsh advfirewall firewall add rule name="XR Hub agent" dir=in action=allow protocol=TCP localport=8765 profile=private
echo.
echo Done. You can close this window.
pause
