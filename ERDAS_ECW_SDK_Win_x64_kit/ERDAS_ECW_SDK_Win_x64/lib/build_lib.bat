@echo off
REM Run this from a "x64 Native Tools Command Prompt for VS" (2015-2022 all work,
REM MSVC name mangling / ABI is compatible across those versions for this DLL).
REM It creates NCSEcw.lib (the MSVC import library for bin\NCSEcw.dll) from NCSEcw.def.
lib /def:NCSEcw.def /out:NCSEcw.lib /machine:x64
echo.
echo Done. In your project: add ..\include to Additional Include Directories,
echo this folder to Additional Library Directories, and NCSEcw.lib to Additional Dependencies.
echo Copy bin\NCSEcw.dll next to your .exe at runtime.
pause
