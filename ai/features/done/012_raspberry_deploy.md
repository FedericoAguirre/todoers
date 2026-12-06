# Raspberry Pi service deployment guide and script

Estimated time: 360 min.

**User story**  
As a DevOps engineer, I want a documented, repeatable process for deploying Todoers to a Raspberry Pi Model B, so that I can follow the same steps every time I install or update the application.

**Scenarios**

1. **Build:** Given a new Todoers release, when I build the binary, then it is ready to be installed or updated as a service on the Raspberry Pi.
2. **Transfer:** Given the binary has been built, when I run `scp` (password auth), then it is copied to the Raspberry Pi's `$HOME` folder.
3. **Service update:** Given the binary is on the Raspberry Pi, when I update the service configuration and restart the service, then the new functionality is available.
4. **Configuration:** Given the Raspberry Pi connection details and Redis parameters are defined in a `.env` file, when I run the deploy script, then it uses those values to perform the deployment.

**Acceptance criteria**

- `README.md` includes a "Raspberry Pi / Service Deployment" section with installation and update instructions.
- A shell script automates the deployment to the Raspberry Pi (build, `scp` copy, service update/restart).
- Any additional helper scripts needed on the Raspberry Pi side are provided.
- `README.md` documents every `.env` variable, and a `.env.example` file is included.

**Assumptions and risks**

- Password auth with `scp`/`ssh` is non-interactive only if `sshpass` is used (or you enter the password each time). This could add time if you want it fully automated, and key-based auth would be more secure and simpler.
- A Raspberry Pi Model B may be ARMv6, which affects the cross-compilation target (for example `GOARM=6` for Go). Confirm the exact board and OS first.
- The estimate assumes a systemd service and an already reachable local Redis instance, and that the Pi is already set up and accessible over the network.
