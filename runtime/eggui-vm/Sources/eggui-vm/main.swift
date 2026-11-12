import Darwin
import EgguiVMRuntime

let code = await EgguiVM.run(arguments: Array(CommandLine.arguments.dropFirst()))
exit(code)
