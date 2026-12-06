// 
// This code is property of Celartem, Inc dba Extensis.
// Copyright (c) 1995-2023. All rights reserved.
// Use permitted only under license from Extensis.
// 
/* PUBLIC */


// This is the code from the User Tutorial/Manual
// (error are not handle, see the other examples for error handling)

#include "main.h"

#include "lidar/MG4PointReader.h"
#include "lidar/FileIO.h"

LT_USE_LIDAR_NAMESPACE

void UserTutorial_iterator()
{
   // open a MG4 File
   MG4PointReader *pointSource = nullptr;
   {
      FileIO *file = FileIO::create();
      // On Windows you should use the wide char * version to handle 
      // paths that can not be represented in the native code page.
      file->init(INPUT_PATH("Tetons_200k.las.sid"), "r");
      pointSource = MG4PointReader::create();
      pointSource->init(file);
      file->release();
      file = nullptr;
   }

   // get some the bulk properties
   PointSource::count_type numPoints = pointSource->getNumPoints();
   size_t numChannels = pointSource->getNumChannels();
   const PointInfo &pointInfo = pointSource->getPointInfo();

   ::fprintf(stdout, "Number of points: %lld\n", numPoints);
   ::fprintf(stdout, "Number of channels: %lu\n", numChannels);
   for(size_t i = 0; i < numChannels; i += 1)
      ::fprintf(stdout, "Channel %lu: %s\n",  i,  pointInfo.getChannel(i).getName());

   // access the point cloud with the PointIterator
   PointData buffer;
   // create buffers for all the channels 1000 long
   buffer.init(pointInfo, 1000);
   // create an iterator of the whole point cloud with all the channels
   PointIterator *iter = pointSource->createIterator(pointSource->getBounds(),
                                                     1.0,
                                                     pointInfo,
                                                     nullptr);

   size_t count;
   // walk the iterator
   while((count = iter->getNextPoints(buffer)) != 0)
   {
      // do some thing with this chunk of the point cloud.
   }
   iter->release();
   iter = nullptr;

   // clean up
   pointSource->release();
   pointSource = nullptr;
}

void UserTutorial_read()
{
   // open a MG4 File
   MG4PointReader *pointSource = nullptr;
   {
      FileIO *file = FileIO::create();
      // On Windows you should use the wide char * version to handle 
      // paths that can not be represented in the native code page.
      file->init(INPUT_PATH("Tetons_200k.las.sid"), "r");
      pointSource = MG4PointReader::create();
      pointSource->init(file);
      file->release();
      file = nullptr;
   }

   // get some the bulk properties
   PointSource::count_type numPoints = pointSource->getNumPoints();
   size_t numChannels = pointSource->getNumChannels();
   const PointInfo &pointInfo = pointSource->getPointInfo();

   ::fprintf(stdout, "Number of points: %lld\n", numPoints);
   ::fprintf(stdout, "Number of channels: %lu\n", numChannels);
   for(size_t i = 0; i < numChannels; i += 1)
      ::fprintf(stdout, "Channel %lu: %s\n",  i,  pointInfo.getChannel(i).getName());

   // access the point cloud with PointSource::read()
   PointData buffer;
   {
      // only decode X, Y, Z
      PointInfo pointInfo;
      pointInfo.init(3);
      size_t i = 0;
      pointInfo.getChannel(i++).init(*pointSource->getChannel(CHANNEL_NAME_X));
      pointInfo.getChannel(i++).init(*pointSource->getChannel(CHANNEL_NAME_Y));
      pointInfo.getChannel(i++).init(*pointSource->getChannel(CHANNEL_NAME_Z));
      buffer.init(pointInfo, 10000);
   }

   pointSource->read(Bounds::Huge(), buffer, nullptr);
   // do some thing with the points

   // clean up
   pointSource->release();
   pointSource = nullptr;
}



