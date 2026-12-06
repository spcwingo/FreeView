// 
// This code is property of Celartem, Inc dba Extensis.
// Copyright (c) 1995-2023. All rights reserved.
// Use permitted only under license from Extensis.
// 
/* PUBLIC */


#include "lidar/Error.h"
#include "lidar/PointSource.h"

#ifdef __ANDROID__
#include <android/log.h>

#define printf(...) ((void)__android_log_print(ANDROID_LOG_INFO, "LidarExample", __VA_ARGS__))
// drop the first (stderr) argument used in UserTutorial.cpp
// #define fprintf(x, ...) (void)__android_log_print(ANDROID_LOG_INFO, "LidarExample", __VA_ARGS__))

#endif



LT_USE_LIDAR_NAMESPACE

#define ASSERT(b) do { if(!(b)) THROW_LIBRARY_ERROR(-1)(#b); } while(0)

void removeFile(const char* file);
void compareFiles(const char* file1, const char* file2);
void compareTXTFiles(const char* file1, const char* file2);
void checkCwd(void);

#if defined(__IPHONE_OS_VERSION_MIN_REQUIRED)
const char *INPUT_PATH(const char *filename);
#define OUTPUT_PATH(filename) ("Documents/" filename)
#elif defined(__ANDROID__)
const char *INPUT_PATH(const char *filename);
const char *OUTPUT_PATH(const char *filename);
#else
#define INPUT_PATH(filename) ("data/" filename)
#define OUTPUT_PATH(filename) (filename)
#endif
