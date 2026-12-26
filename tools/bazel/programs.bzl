"""A folder with programs beside each other, as `grove` looks for its extensions in its own folder."""

def _programs_folder_impl(ctx):
    folder = ctx.actions.declare_directory(ctx.label.name)
    programs = [target[DefaultInfo].files_to_run.executable for target in ctx.attr.programs]
    ctx.actions.run_shell(
        inputs = programs,
        outputs = [folder],
        arguments = [folder.path] + [program.path for program in programs],
        # Copies: a program finds its folder by its real path.
        command = 'out=$1; shift; for program; do cp -L "$program" "$out/"; done; chmod 755 "$out"/*',
        mnemonic = "ProgramsFolder",
    )
    return [DefaultInfo(files = depset([folder]), runfiles = ctx.runfiles([folder]))]

programs_folder = rule(
    implementation = _programs_folder_impl,
    attrs = {"programs": attr.label_list(mandatory = True, cfg = "target")},
)
