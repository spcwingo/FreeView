Examples for LizardTech LiDAR SDK

The example applications must be run from within this directory,
as they contain hard-coded references to files within the data dir.

For Android, complete the following steps before you run the example applications:
1. Set up the development environment for NDK development. For more information,
   see http://developer.android.com.
   NOTE: This SDK was compiled using the clang 14.0.6 compiler with exceptions enabled,
         linked to the c++_shared library (libc++_shared.so), and
         the android-24 ABI (APP_PLATFORM) using android-ndk-r25b.
2. Copy the Lidar_DSDK/examples/data directory to /sdcard/LidarDSDK/data on the
   target device or emulator. Alternatively, modify the INPUT_PATH and OUTPUT_PATH
   variables defined in the support.h file.