"""Grove.app: the bundle that rules_apple builds, with the programs added."""

def _grove_app_impl(ctx):
    archive = ctx.actions.declare_file("Grove.app.zip")
    programs = ctx.file.programs

    # Added here and not by macos_application, which would build every program once more, for its own configuration.
    ctx.actions.run(
        executable = ctx.executable._assemble,
        inputs = [ctx.file.bundle, programs],
        outputs = [archive],
        arguments = [ctx.file.bundle.path, programs.path, archive.path],
        mnemonic = "GroveApp",
        progress_message = "Assembling Grove.app",
    )
    return [DefaultInfo(files = depset([archive]))]

grove_app = rule(
    implementation = _grove_app_impl,
    attrs = {
        "bundle": attr.label(mandatory = True, allow_single_file = [".zip"]),
        "programs": attr.label(mandatory = True, allow_single_file = True),
        "_assemble": attr.label(
            default = "//app:assemble.sh",
            allow_single_file = True,
            cfg = "exec",
            executable = True,
        ),
    },
)
