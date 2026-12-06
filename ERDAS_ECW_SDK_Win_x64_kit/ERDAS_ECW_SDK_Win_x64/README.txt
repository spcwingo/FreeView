ERDAS ECW/JP2 SDK - Windows x64 compile kit (assembled from free public sources)
================================================================================

WHY THIS EXISTS
---------------
There is no longer a public direct download of the official Windows SDK zip
(ERDAS_ECW_JPEG_2000_SDK_5.5.0.zip) - Hexagon moved it behind its Licensing
Portal / a read-only redistributable request form. This kit rebuilds the three
pieces you need to compile against NCSEcw.dll on Windows from free sources
that are still online, so you can keep working. Desktop read/decode use is
free under Hexagon's terms; ECW/JP2 *encoding* and server use require a paid
OEM license key from Hexagon (the DLL checks for it at runtime).

CONTENTS
--------
include\            185 headers - full SDK header set (NCSECWClient.h, NCSFile.h,
                    NCSEcw\..., NCSJP2..., API\..., etc.)
bin\NCSEcw.dll      SDK v5.5.0.2268 (Update 4), Windows x64, 7,133,472 bytes.
                    Source: OSGeo4W's current gdal-ecw package (the same package
                    QGIS/GDAL on Windows ships), which bundles the ECW 5.x runtime.
lib\NCSEcw.def      Export definition generated from that exact DLL
                    (6,328 exports - every C and C++ symbol it exports).
lib\build_lib.bat   Run it in a "x64 Native Tools Command Prompt for VS" to
                    generate NCSEcw.lib with the Visual Studio librarian:
                      lib /def:NCSEcw.def /out:NCSEcw.lib /machine:x64
EULA.txt            The SDK's read-only EULA from the header distribution - read it.

VERSION NOTE (important)
------------------------
The headers are from SDK v5.2.1.265 - the newest complete header set I could
find publicly hosted. The DLL is v5.5.0.2268. The classic C API (NCSOpenFile,
NCSCloseFileView, the NCSECWClient C functions, etc.) and the main C++ client
classes are unchanged between 5.2 and 5.5, and GDAL builds against this same
family - so normal read-side code compiles and links fine. If your project
uses a brand-new 5.5-only C++ class and you get an unresolved external, that
symbol IS in the .def/DLL; it just means that class's declaration changed
after 5.2.1 - in that case get the exact 5.5 headers via Hexagon Support's
"ERDAS ECW/JP2 SDK Read-Only Redistributable Request" form (free for desktop
read-only) and drop them over include\ - the .lib/.dll here are already 5.5.

USE
---
1. Run lib\build_lib.bat once -> NCSEcw.lib appears in lib\.
2. Project settings: Additional Include Directories = include\
   Additional Library Directories = lib\ ; Additional Dependencies = NCSEcw.lib
3. Copy bin\NCSEcw.dll beside your .exe (or onto PATH) for runtime.
4. Static alternative in the official SDK is NCSEcwS.lib (vc141\x64) - not
   included here; it only ships in the gated official zip.

32-BIT: this kit is x64 only. A 32-bit NCSEcw.dll exists in the old OSGeo4W
v1 (x86) gdal-ecw packages if you need Win32 - the same .def trick works.

Sources:
- Headers/EULA: github.com/winsento/geoserver-ecw  (libs/erdas/)
- DLL: download.osgeo.org/osgeo4w/v2/x86_64/release/gdal/gdal-ecw/
       gdal-ecw-3.13.3-4.tar.bz2 -> bin/NCSEcw.dll
