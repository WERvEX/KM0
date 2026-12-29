# KM0 Studio scheduling adapter

This optional adapter calls the installed KM0 Runner scheduler. Tested with km0-runner 0.3.1. Install the trusted Runner package into a separate Python 3.10+ environment. Set KM0_RUNNER_PYTHON to its absolute Python executable path and KM0_RUNNER to this studio.py file before launching Studio. No Runner process runs at startup.

Only task indices, file indices, dependencies and completed indices are provided on stdin. The scheduler validates the dependency graph. The adapter prioritizes the longest remaining chain and returns up to two ready tasks. Studio validates the result and handles all CLI calls and file changes. No pi installation is required for this mode.

Remove both environment variables to return to standalone scheduling. Use trusted code only. The adapter and Python environment run with your account's permissions.
